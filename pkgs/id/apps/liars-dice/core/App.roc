import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import lib.RocList
import hash.Blake3
import primitives.Cohort
import hidden.HiddenView

## liars-dice: Liar's Dice for 2 to 6 seats with per-viewer views and
## committed dice.
##
## Hidden-information game suite (#21455). Pure and deterministic: the app
## never reads a clock or a random source. A seat's dice come from the
## BLAKE3 of the world seed, the round, the seat and a salt the seat
## chooses, so nobody can pick their own dice and the same commands give the
## same game on every platform.
##
## - Every seat starts with five dice. `seats <n>` picks 2 to 6 seats before
##   the first roll.
## - Each round, every seat still in the game runs `roll <salt>`. That rolls
##   its dice and commits to them as the SHA-256 of `salt|round|dice`, which
##   goes into the journal. Bidding starts once every seat has committed.
## - On your turn, `bid <quantity> <face>` claims there are at least that
##   many dice showing that face among all the dice in play. A bid must
##   raise the last one: more dice, or the same number of a higher face.
## - Instead of bidding you can `liar` (or `call`). Every seat's dice and salt
##   are then revealed and checked against its commitment. If the bid holds,
##   the caller loses a die; if not, the bidder does. The loser opens the
##   next round. A seat with no dice is out, and the last seat with dice wins.
## - Every view is a projection for one viewer (`as p1`, `as spectator`). A
##   seat sees only its own dice; other seats show a count until the reveal.
##   Records carry commitments, counts and the journal, never unrevealed dice.
## - `solo` (or `cpu`) makes every seat after `p1` a computer seat and puts
##   the viewer on `p1`; `solo` again returns to hotseat. A computer seat
##   decides from its own dice and the public bid and counts only, rolls
##   with its own salt, and its dice and salt stay hidden until a reveal,
##   exactly like a human seat's. `roll` with no salt picks one for the
##   viewer, `raise` makes a sensible bid for the viewer, `hint` reports
##   the viewer's count and the expected count among the other dice, and
##   `next` starts another game once one is over.

Seat : {
    name : Str,
    count : U64,
    dice : List(U64),
    salt : Str,
    commit : Str,
}

Bid : { seat : U64, qty : U64, face : U64 }

Model : {
    difficulty : Str,
    seats : List(Seat),
    viewer : Str,
    phase : Str,
    round : U64,
    turn : U64,
    bid : Bid,
    has_bid : Bool,
    winner : Str,
    seed : U64,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    cpu : Bool,
}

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

start_dice : U64
start_dice = 5

max_seats : U64
max_seats = 6

no_bid : Bid
no_bid = { seat: 0, qty: 0, face: 0 }

seat_name : U64 -> Str
seat_name = |i| "p${U64.to_str(i + 1)}"

fresh_seat : U64 -> Seat
fresh_seat = |i| { name: seat_name(i), count: start_dice, dice: [], salt: "", commit: "" }

new_game : U64, U64 -> Model
new_game = |seed, n| {
    difficulty: "normal",
    seats: List.map(RocList.indices(n), fresh_seat),
    viewer: "p1",
    phase: "roll",
    round: 1,
    turn: 0,
    bid: no_bid,
    has_bid: Bool.False,
    winner: "",
    seed: seed,
    journal: [],
    steps: 0,
    last_msg: "READY liars-dice viewer=p1 round=1 roll to start",
    cpu: Bool.False,
}

init : U64 -> Model
init = |seed| new_game(seed, 2)

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: solo | as p1..p6|spectator | seats <2-6> | roll [salt] | bid <quantity> <face> | raise | liar | hint | next | reset | quit. Salts are 8 to 64 of a-z 0-9 - _"

# --- Command dispatch ------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    acted = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "seats" => handle_seats(model, arg(cmd.args, 0))
        "roll" => handle_roll(model, if arg(cmd.args, 0) == "" { auto_salt(model) } else { arg(cmd.args, 0) })
        "bid" => handle_bid(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "raise" => handle_raise(model)
        "liar" => handle_call(model)
        "call" => handle_call(model)
        "solo" => handle_solo(model)
        "cpu" => handle_solo(model)
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "reset" => {
            fresh = new_game(model.seed, List.len(model.seats))
            viewer = if model.cpu and model.viewer != "spectator" { "p1" } else { model.viewer }
            { ..fresh, viewer: viewer, cpu: model.cpu, last_msg: "RESET liars-dice" }
        }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE liars-dice" }
        _ => fail(model, "unknown_command ${cmd.command}")
    }
    next = maybe_drive(acted, cmd.command)
    if cmd.command == "" {
        next
    } else {
        { ..next, steps: next.steps + 1 }
    }
}

## After a move that can hand the table to a computer seat, let the
## computer seats roll or bid until the human is needed again. A command
## that only set the table up keeps its own message in front.
maybe_drive : Model, Str -> Model
maybe_drive = |model, command| {
    drives = List.any(["roll", "bid", "raise", "liar", "call", "solo", "cpu", "reset", "seats", "next"], |c| c == command)
    if drives and model.cpu and !(Str.starts_with(model.last_msg, "ERROR")) {
        driven = drive_cpu(model, 200)
        setup = List.any(["solo", "cpu", "reset", "seats", "next"], |c| c == command)
        if setup and driven.last_msg != model.last_msg {
            { ..driven, last_msg: "${model.last_msg}; ${driven.last_msg}" }
        } else {
            driven
        }
    } else {
        model
    }
}

## The salt `roll` picks for the viewer when none is given.
auto_salt : Model -> Str
auto_salt = |model| "auto-${model.viewer}-r${U64.to_str(model.round)}-s${U64.to_str(model.seed)}"

handle_solo : Model -> Model
handle_solo = |model| {
    if model.cpu {
        { ..model, cpu: Bool.False, last_msg: "SOLO cpu off: hotseat, every seat is human" }
    } else {
        { ..model, cpu: Bool.True, viewer: "p1", last_msg: "SOLO cpu on: you are p1, every other seat is cpu" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        fail(model, "game_not_over")
    } else {
        fresh = new_game(model.seed + 1, List.len(model.seats))
        viewer = if model.cpu and model.viewer != "spectator" { "p1" } else { model.viewer }
        { ..fresh, viewer: viewer, cpu: model.cpu, last_msg: "NEXT liars-dice seed=${U64.to_str(model.seed + 1)} roll to start" }
    }
}

fail : Model, Str -> Model
fail = |model, reason| { ..model, last_msg: "ERROR: ${reason}" }

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if model.cpu and who != "p1" and who != "spectator" {
        fail(model, "cpu_seat_hidden")
    } else if who == "spectator" or List.any(model.seats, |s| s.name == who) {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        fail(model, "invalid_viewer")
    }
}

handle_seats : Model, Str -> Model
handle_seats = |model, text| {
    n = RocText.digits_u64_or(text, 19, 0)
    if model.round != 1 or model.phase != "roll" or List.any(model.seats, |s| s.commit != "") {
        fail(model, "seats_fixed_once_rolling_starts")
    } else if n < 2 or n > max_seats {
        fail(model, "seats_must_be_2_to_6")
    } else {
        fresh = new_game(model.seed, n)
        viewer = if model.cpu and model.viewer != "spectator" { "p1" } else if List.any(fresh.seats, |s| s.name == model.viewer) or model.viewer == "spectator" { model.viewer } else { "p1" }
        { ..fresh, viewer: viewer, cpu: model.cpu, steps: model.steps, last_msg: "SEATS ${U64.to_str(n)}" }
    }
}

handle_roll : Model, Str -> Model
handle_roll = |model, salt| {
    if model.phase != "roll" {
        fail(model, "not_rolling")
    } else {
        match find_seat(model, model.viewer) {
            Err(_) => fail(model, "spectator_cannot_act")
            Ok(found) => {
                seat = found.seat
                if seat.count == 0 {
                    fail(model, "out_of_the_game")
                } else if seat.commit != "" {
                    fail(model, "already_rolled")
                } else if !valid_salt(salt) {
                    fail(model, "invalid_salt")
                } else {
                    dice = roll_dice(model.seed, model.round, seat.name, salt, seat.count)
                    commit = commitment(salt, model.round, dice)
                    committed = put_seat(model, found.index, { ..seat, dice: dice, salt: salt, commit: commit })
                    logged = { ..committed, journal: List.append(committed.journal, "${seat.name} committed ${commit}") }
                    if List.all(logged.seats, |s| s.count == 0 or s.commit != "") {
                        opener = seat_at(logged, logged.turn).name
                        {
                            ..logged,
                            phase: "bid",
                            journal: List.append(logged.journal, "round ${U64.to_str(model.round)}: ${U64.to_str(dice_in_play(logged))} dice in play, ${opener} bids first"),
                            last_msg: "ROLLED ${seat.name} commit=${short_commit(commit)} BID ${opener} opens",
                        }
                    } else {
                        { ..logged, last_msg: "ROLLED ${seat.name} commit=${short_commit(commit)}" }
                    }
                }
            }
        }
    }
}

handle_bid : Model, Str, Str -> Model
handle_bid = |model, qty_text, face_text| {
    qty = RocText.digits_u64_or(qty_text, 19, 0)
    face = RocText.digits_u64_or(face_text, 19, 0)
    bidder = seat_at(model, model.turn)
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else if model.viewer != bidder.name {
        fail(model, "not_your_turn ${bidder.name} to act")
    } else if face < 1 or face > 6 {
        fail(model, "face_must_be_1_to_6")
    } else if qty < 1 or qty > dice_in_play(model) {
        fail(model, "quantity_must_be_1_to_${U64.to_str(dice_in_play(model))}")
    } else if model.has_bid and !(raises(model.bid, qty, face)) {
        fail(model, "bid_must_raise ${fmt_bid(model.bid)}")
    } else {
        placed = { seat: model.turn, qty: qty, face: face }
        next_turn = next_alive(model, model.turn)
        {
            ..model,
            bid: placed,
            has_bid: Bool.True,
            turn: next_turn,
            journal: List.append(model.journal, "${bidder.name} bids ${fmt_bid(placed)}"),
            last_msg: "BID ${bidder.name} ${fmt_bid(placed)} NEXT ${seat_at(model, next_turn).name}",
        }
    }
}

raises : Bid, U64, U64 -> Bool
raises = |current, qty, face| qty > current.qty or (qty == current.qty and face > current.face)

handle_call : Model -> Model
handle_call = |model| {
    caller = seat_at(model, model.turn)
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else if model.viewer != caller.name {
        fail(model, "not_your_turn ${caller.name} to act")
    } else if !model.has_bid {
        fail(model, "no_bid_to_call")
    } else {
        bid = model.bid
        bidder = seat_at(model, bid.seat)
        actual = face_count(model, bid.face)
        holds_up = actual >= bid.qty
        loser_index = if holds_up { model.turn } else { bid.seat }
        reveals = List.keep_if(List.map(model.seats, |s| reveal_line(model, s)), |line| line != "")
        verdict = if holds_up { "the bid holds" } else { "the bid fails" }
        loser_name = seat_at(model, loser_index).name
        outcome = "${caller.name} called ${bidder.name}'s ${fmt_bid(bid)}: ${U64.to_str(actual)} showing ${face_word(bid.face)}, ${verdict}, ${loser_name} loses a die"
        lost = lose_die(model, loser_index)
        logged = { ..lost, journal: List.concat(lost.journal, List.append(reveals, outcome)) }
        alive = List.keep_if(logged.seats, |s| s.count > 0)
        if List.len(alive) == 1 {
            champion = List.first(alive) ?? fresh_seat(0)
            {
                ..logged,
                phase: "over",
                winner: champion.name,
                journal: List.append(logged.journal, "${champion.name} wins"),
                last_msg: "CALLED ${U64.to_str(actual)} showing, ${loser_name} loses a die. WIN ${champion.name}",
            }
        } else {
            opener = if seat_at(logged, loser_index).count > 0 { loser_index } else { next_alive(logged, loser_index) }
            cleared = List.map(logged.seats, |s| { ..s, dice: [], salt: "", commit: "" })
            {
                ..logged,
                seats: cleared,
                phase: "roll",
                round: model.round + 1,
                turn: opener,
                bid: no_bid,
                has_bid: Bool.False,
                last_msg: "CALLED ${U64.to_str(actual)} showing, ${loser_name} loses a die. ROUND ${U64.to_str(model.round + 1)} roll",
            }
        }
    }
}

# --- Solo computer seats, raise and hint -----------------------------------

## How many of one seat's own dice show `face`. A computer seat (and a
## hint) may look at this and at public state, never at another seat's dice.
own_count : Seat, U64 -> U64
own_count = |seat, face| List.count_if(seat.dice, |d| d == face)

## The face a seat holds most of, ties to the higher face, among faces
## above `above` (0 for every face). Face 0 when no face qualifies.
best_face_above : Seat, U64 -> { face : U64, count : U64 }
best_face_above = |seat, above| List.fold(RocList.indices(6), { face: 0, count: 0 }, |best, i| {
    face = i + 1
    count = own_count(seat, face)
    if face > above and (count > best.count or (count == best.count and face > best.face)) {
        { face: face, count: count }
    } else {
        best
    }
})

best_face : Seat -> { face : U64, count : U64 }
best_face = |seat| best_face_above(seat, 0)

## Dice held by every seat but this one: public counts only.
other_dice : Model, U64 -> U64
other_dice = |model, index| dice_in_play(model) - seat_at(model, index).count

## The expected number of one face among `others` dice, in tenths.
expected_tenths : U64 -> U64
expected_tenths = |others| others * 10 / 6

tenths_text : U64 -> Str
tenths_text = |tenths| "${U64.to_str(tenths / 10)}.${U64.to_str(tenths % 10)}"

## A sensible bid for the seat at `index`, from its own dice and the public
## bid: opening, its best face for what it holds plus what the other dice
## are expected to add; facing a bid, the same quantity of a higher face it
## holds most of, else one more of its best face. Not `ok` when no raise
## fits under the dice in play.
raise_choice : Model, U64 -> { qty : U64, face : U64, ok : Bool }
raise_choice = |model, index| {
    seat = seat_at(model, index)
    if !(model.has_bid) {
        best = best_face(seat)
        wanted = best.count + other_dice(model, index) / 6
        qty = if wanted < 1 { 1 } else if wanted > dice_in_play(model) { dice_in_play(model) } else { wanted }
        { qty: qty, face: best.face, ok: Bool.True }
    } else {
        higher = best_face_above(seat, model.bid.face)
        if higher.face != 0 {
            { qty: model.bid.qty, face: higher.face, ok: Bool.True }
        } else if model.bid.qty + 1 <= dice_in_play(model) {
            { qty: model.bid.qty + 1, face: best_face(seat).face, ok: Bool.True }
        } else {
            { qty: model.bid.qty, face: model.bid.face, ok: Bool.False }
        }
    }
}

handle_raise : Model -> Model
handle_raise = |model| {
    bidder = seat_at(model, model.turn)
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else if model.viewer != bidder.name {
        fail(model, "not_your_turn ${bidder.name} to act")
    } else {
        choice = raise_choice(model, model.turn)
        if choice.ok {
            handle_bid(model, U64.to_str(choice.qty), U64.to_str(choice.face))
        } else {
            fail(model, "no_raise_possible_call_liar")
        }
    }
}

## The viewer's own count of the bid face (or of its best face before any
## bid) and what the other dice are expected to add. Nothing changes.
handle_hint : Model -> Model
handle_hint = |model| match find_seat(model, model.viewer) {
    Err(_) => fail(model, "spectator_cannot_act")
    Ok(found) => {
        seat = found.seat
        others = other_dice(model, found.index)
        expected = expected_tenths(others)
        if seat.count == 0 {
            fail(model, "out_of_the_game")
        } else if model.phase == "roll" {
            { ..model, last_msg: "HINT roll to see your dice; each face is expected ${tenths_text(expected)} among the ${U64.to_str(others)} other dice" }
        } else if model.phase != "bid" {
            { ..model, last_msg: "HINT game over; next starts another game" }
        } else {
            face = if model.has_bid { model.bid.face } else { best_face(seat).face }
            own = own_count(seat, face)
            opening = if model.has_bid { "bid is ${fmt_bid(model.bid)}; " } else { "no bid yet; " }
            { ..model, last_msg: "HINT ${opening}you hold ${U64.to_str(own)} of face ${U64.to_str(face)}; expected ${tenths_text(expected)} among ${U64.to_str(others)} other dice; expected total ${tenths_text(own * 10 + expected)}" }
        }
    }
}

## The first computer seat still to roll this round, or the seat count.
first_unrolled_cpu : Model -> U64
first_unrolled_cpu = |model| List.fold(List.map_with_index(model.seats, |s, i| { index: i, seat: s }), List.len(model.seats), |found, e| {
    if found < List.len(model.seats) {
        found
    } else if e.index > 0 and e.seat.count > 0 and e.seat.commit == "" {
        e.index
    } else {
        found
    }
})

## One computer bid or call for the seat on turn, from its own dice and the
## public bid: it calls when the bid asks for more than a whole die beyond
## what it holds plus what the other dice are expected to add, and when no
## raise fits; otherwise it raises.
cpu_slack : Str -> U64
cpu_slack = |diff| match diff {
    "easy" => 20
    "hard" => 5
    "insane" => 2
    "expert" => 2
    _ => 10
}

cpu_bid_or_call : Model -> Model
cpu_bid_or_call = |model| {
    seat = seat_at(model, model.turn)
    choice = raise_choice(model, model.turn)
    slack = cpu_slack(model.difficulty)
    too_much = model.has_bid and model.bid.qty * 10 > own_count(seat, model.bid.face) * 10 + expected_tenths(other_dice(model, model.turn)) + slack
    if too_much or !(choice.ok) {
        handle_call(model)
    } else {
        handle_bid(model, U64.to_str(choice.qty), U64.to_str(choice.face))
    }
}

## Let computer seats roll and bid until the human seat is needed, the
## game is over, or the fuel runs out. Each computer seat acts through the
## same handlers a human seat uses, with the viewer set to that seat for
## the move and restored after it, so its dice and salt enter only its own
## commitment until a reveal.
drive_cpu : Model, U64 -> Model
drive_cpu = |model, fuel| {
    if !(model.cpu) or fuel == 0 {
        model
    } else if model.phase == "roll" {
        index = first_unrolled_cpu(model)
        if index >= List.len(model.seats) {
            model
        } else {
            seat = seat_at(model, index)
            salt = "cpu-${seat.name}-r${U64.to_str(model.round)}-s${U64.to_str(model.seed)}"
            cpu_roll = handle_roll({ ..model, viewer: seat.name }, salt)
            if Str.starts_with(cpu_roll.last_msg, "ERROR") {
                { ..model, last_msg: cpu_roll.last_msg }
            } else {
                drive_cpu({ ..cpu_roll, viewer: model.viewer }, fuel - 1)
            }
        }
    } else if model.phase == "bid" and model.turn != 0 {
        acted = cpu_bid_or_call({ ..model, viewer: seat_at(model, model.turn).name })
        if Str.starts_with(acted.last_msg, "ERROR") {
            { ..model, last_msg: acted.last_msg }
        } else {
            drive_cpu({ ..acted, viewer: model.viewer }, fuel - 1)
        }
    } else {
        model
    }
}

## One seat's reveal: its dice and salt, and whether they still match both
## its commitment and the dice its salt rolls.
reveal_line : Model, Seat -> Str
reveal_line = |model, seat| {
    if seat.count == 0 {
        ""
    } else {
        rerolled = roll_dice(model.seed, model.round, seat.name, seat.salt, seat.count)
        ok = commitment(seat.salt, model.round, seat.dice) == seat.commit and rerolled == seat.dice
        mark = if ok { "ok" } else { "mismatch" }
        "${seat.name} reveals ${dice_text(seat.dice)} salt=${seat.salt} ${mark}"
    }
}

lose_die : Model, U64 -> Model
lose_die = |model, index| {
    seat = seat_at(model, index)
    left = if seat.count > 0 { seat.count - 1 } else { 0 }
    out_note = if left == 0 { ["${seat.name} is out"] } else { [] }
    updated = put_seat(model, index, { ..seat, count: left })
    { ..updated, journal: List.concat(updated.journal, out_note) }
}

# --- Dice ------------------------------------------------------------------

## The dice a seat rolls: bytes of BLAKE3(`seed|round|seat|salt`), each byte
## below 252 giving one die (byte % 6 + 1) so every face is equally likely.
## Should a hash run short, the next block hashes the previous digest.
roll_dice : U64, U64, Str, Str, U64 -> List(U64)
roll_dice = |seed, round, name, salt, count| {
    source = Str.to_utf8("${U64.to_str(seed)}|${U64.to_str(round)}|${name}|${salt}")
    dice_from(blake3_bytes(source), count, [], 0)
}

dice_from : List(U8), U64, List(U64), U64 -> List(U64)
dice_from = |bytes, count, acc, idx| {
    if List.len(acc) >= count {
        acc
    } else if idx >= List.len(bytes) {
        dice_from(blake3_bytes(bytes), count, acc, 0)
    } else {
        b = (List.get(bytes, idx) ?? 255).to_u64()
        if b < 252 {
            dice_from(bytes, count, List.append(acc, b % 6 + 1), idx + 1)
        } else {
            dice_from(bytes, count, acc, idx + 1)
        }
    }
}

commitment : Str, U64, List(U64) -> Str
commitment = |salt, round, dice| Blake3.hash_bytes(Str.to_utf8("${salt}|${U64.to_str(round)}|${dice_text(dice)}"))

dice_text : List(U64) -> Str
dice_text = |dice| Str.join_with(List.map(dice, |d| U64.to_str(d)), ",")

face_count : Model, U64 -> U64
face_count = |model, face| List.fold(model.seats, 0, |acc, s| acc + List.count_if(s.dice, |d| d == face))

dice_in_play : Model -> U64
dice_in_play = |model| List.fold(model.seats, 0, |acc, s| acc + s.count)

valid_salt : Str -> Bool
valid_salt = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 8 and len <= 64 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
}

fmt_bid : Bid -> Str
fmt_bid = |bid| "${U64.to_str(bid.qty)}x${U64.to_str(bid.face)}"

face_word : U64 -> Str
face_word = |face| match face {
    1 => "ones"
    2 => "twos"
    3 => "threes"
    4 => "fours"
    5 => "fives"
    _ => "sixes"
}

# --- Seats -----------------------------------------------------------------

find_seat : Model, Str -> Try({ index : U64, seat : Seat }, [NotFound])
find_seat = |model, name| {
    indexed = List.map_with_index(model.seats, |s, i| { index: i, seat: s })
    List.find_first(indexed, |e| e.seat.name == name)
}

seat_at : Model, U64 -> Seat
seat_at = |model, idx| List.get(model.seats, idx) ?? fresh_seat(0)

put_seat : Model, U64, Seat -> Model
put_seat = |model, index, seat| { ..model, seats: List.map_with_index(model.seats, |s, i| if i == index { seat } else { s }) }

## The next seat after `from`, going round the table, that still has dice.
next_alive : Model, U64 -> U64
next_alive = |model, from| next_alive_loop(model, from, 1)

next_alive_loop : Model, U64, U64 -> U64
next_alive_loop = |model, from, step| {
    n = List.len(model.seats)
    if n == 0 or step > n {
        from
    } else {
        candidate = (from + step) % n
        if seat_at(model, candidate).count > 0 { candidate } else { next_alive_loop(model, from, step + 1) }
    }
}

# --- Projection ------------------------------------------------------------

## The lines one viewer may see: its own dice, and only counts and
## commitments for every other seat.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    matching = List.keep_if(RocList.indices(List.len(model.seats)), |i| (seat_at(model, i)).name == viewer)
    idx = if List.len(matching) == 1 { List.get(matching, 0) ?? List.len(model.seats) } else { List.len(model.seats) }
    flags = List.map_with_index(model.seats, |seat, i| i == idx and seat.count > 0 and seat.commit != "" and List.len(seat.dice) == seat.count and (!model.cpu or i == 0))
    rolls = HiddenView.by_visibility(idx, flags, List.map(model.seats, |seat| seat.dice))
    List.map_with_index(model.seats, |s, i| {
        roll_status = if s.commit == "" { "not rolled" } else { "committed ${short_commit(s.commit)}" }
        mark = if model.cpu and i > 0 { " (cpu)" } else { "" }
        if s.count == 0 {
            "${s.name}: out${mark}"
        } else match List.get(rolls, i) ?? Redacted(0) {
            Visible(dice) => "${s.name}: ${U64.to_str(s.count)} dice [${dice_text(dice)}] ${roll_status}${mark}"
            Redacted(_) => "${s.name}: ${U64.to_str(s.count)} dice ${roll_status}${mark}"
        }
    })
}

status_line : Model -> Str
status_line = |model| {
    turn = seat_at(model, model.turn).name
    bid = if model.has_bid { fmt_bid(model.bid) } else { "none" }
    state = match model.phase {
        "roll" => "waiting=${waiting(model)}"
        "bid" => "turn=${turn} bid=${bid}"
        _ => "winner=${model.winner}"
    }
    "LIARS-DICE viewer=${model.viewer} round=${U64.to_str(model.round)} phase=${model.phase} ${state} dice=${U64.to_str(dice_in_play(model))}"
}

waiting : Model -> Str
waiting = |model| {
    names = List.map(List.keep_if(model.seats, |s| s.count > 0 and s.commit == ""), |s| s.name)
    if List.is_empty(names) { "none" } else { Str.join_with(names, ",") }
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), |e| Ui.item_text(e))
    seats = List.map(projection(model, model.viewer), |l| Ui.item_text(l))
    root = Ui.document([
        Ui.page("Liar's Dice", [
            Ui.heading(1, "Liar's Dice as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", seats)]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("liars-dice", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Liar's Dice", root, [
        Ui.action("solo", "solo", "Solo against the cpu"),
        Ui.action("roll", "roll", "Roll and commit"),
        Ui.action("bid", "bid 2 3", "Bid"),
        Ui.action("raise", "raise", "Raise for me"),
        Ui.action("liar", "liar", "Call liar"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Next game"),
        Ui.action("reset", "reset", "New game"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    n = List.len(model.journal)
    recent = List.map(List.drop_first(model.journal, if n > 4 { n - 4 } else { 0 }), |e| "  | ${e}")
    buttons = "[Solo] [Roll] [Raise] [Liar] [Hint] [Next]"
    Line.format_lines(List.concat(List.concat(List.prepend(body, status_line(model)), recent), [buttons, model.last_msg]))
}

# --- Records, snapshot, restore --------------------------------------------

## Records carry counts, commitments and the journal. Dice reach them only
## through the journal, after a call reveals them.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    winner_dice = List.fold(model.seats, 0, |acc, s| if s.name == model.winner { s.count } else { acc })
    base_score = if model.winner == "" { 0 } else { winner_dice * 100 + model.round * 10 }
    scaled_score = Cohort.difficulty_score_bonus(base_score, model.difficulty)
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("liars-dice") },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "round", value: RocJson.Number(U64.to_str(model.round)) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "bid", value: RocJson.String(if model.has_bid { fmt_bid(model.bid) } else { "" }) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "counts", value: RocJson.Array(List.map(model.seats, |s| RocJson.Number(U64.to_str(s.count)))) },
        { key: "commits", value: RocJson.Array(List.map(model.seats, |s| RocJson.String(s.commit))) },
        { key: "journal", value: RocJson.from_strings(model.journal) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "cpu", value: RocJson.Bool(model.cpu) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("liars-dice") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array(List.map(model.seats, |s| RocJson.String(s.name))) },
                { key: "outcome", value: RocJson.String(if model.winner == "" { "in_progress" } else { model.winner }) },
                { key: "score", value: RocJson.Number(U64.to_str(scaled_score)) },
            ]),
        },
    ]), "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    base_fields = [
        { key: "v", value: RocJson.String("LDICE1") },
        { key: "viewer", value: RocJson.String(model.viewer) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "round", value: RocJson.Number(U64.to_str(model.round)) },
        { key: "turn", value: RocJson.Number(U64.to_str(model.turn)) },
        { key: "has_bid", value: RocJson.Bool(model.has_bid) },
        { key: "bid_seat", value: RocJson.Number(U64.to_str(model.bid.seat)) },
        { key: "bid_qty", value: RocJson.Number(U64.to_str(model.bid.qty)) },
        { key: "bid_face", value: RocJson.Number(U64.to_str(model.bid.face)) },
        { key: "winner", value: RocJson.String(model.winner) },
        { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "cpu", value: RocJson.Bool(model.cpu) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "journal", value: RocJson.from_strings(model.journal) },
        {
            key: "seats",
            value: RocJson.Array(List.map(model.seats, |s| RocJson.Object([
                { key: "name", value: RocJson.String(s.name) },
                { key: "count", value: RocJson.Number(U64.to_str(s.count)) },
                { key: "dice", value: RocJson.String(dice_text(s.dice)) },
                { key: "salt", value: RocJson.String(s.salt) },
                { key: "commit", value: RocJson.String(s.commit) },
            ]))),
        },
    ]
    fields = if model.difficulty != "normal" {
        List.append(base_fields, { key: "difficulty", value: RocJson.String(model.difficulty) })
    } else {
        base_fields
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

## A snapshot is taken back only if its table is one play could reach:
## seats p1 to pN (2 to 6), at most five dice each, rolled dice that match the
## seat's count, a known phase, and a turn and bid seat on the table.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "LDICE1" {
            init(0)
        } else {
            seats = List.map(json_array_or(obj, "seats"), restore_seat)
            n = List.len(seats)
            phase = RocJson.get_string_or(obj, "phase", "roll")
            names_ok = List.all(List.map_with_index(seats, |s, i| s.name == seat_name(i)), |ok| ok)
            seats_ok = List.all(seats, |s| s.count <= start_dice and (List.is_empty(s.dice) or List.len(s.dice) == s.count or (phase == "over" and s.count == 0 and List.len(s.dice) == 1)) and List.all(s.dice, |d| d >= 1 and d <= 6))
            turn = RocJson.get_digits_u64_or(obj, "turn", 19, 0)
            bid = { seat: RocJson.get_digits_u64_or(obj, "bid_seat", 19, 0), qty: RocJson.get_digits_u64_or(obj, "bid_qty", 19, 0), face: RocJson.get_digits_u64_or(obj, "bid_face", 19, 0) }
            seed = RocJson.get_digits_u64_or(obj, "seed", 19, 0)
            cpu = RocJson.get_bool_or(obj, "cpu", Bool.False)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            if n < 2 or n > max_seats or !names_ok or !seats_ok or !(List.any(["roll", "bid", "over"], |p| p == phase)) or turn >= n or bid.seat >= n or bid.face > 6 {
                init(seed)
            } else {
                {
                    difficulty: match Cohort.parse_difficulty(RocJson.get_string_or(obj, "difficulty", "normal")) {
                        Ok(d) => d
                        Err(_) => "normal"
                    },
                    seats: seats,
                    viewer: if cpu and viewer != "spectator" { "p1" } else if viewer == "spectator" or List.any(seats, |s| s.name == viewer) { viewer } else { "p1" },
                    phase: phase,
                    round: RocJson.get_digits_u64_or(obj, "round", 19, 1),
                    turn: turn,
                    bid: bid,
                    has_bid: RocJson.get_bool_or(obj, "has_bid", Bool.False),
                    winner: RocJson.get_string_or(obj, "winner", ""),
                    seed: seed,
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY liars-dice")),
                    cpu: cpu,
                }
            }
        }
}

restore_seat : RocJson -> Seat
restore_seat = |item| {
    dice_str = RocJson.get_string_or(item, "dice", "")
    {
        name: RocJson.get_string_or(item, "name", ""),
        count: RocJson.get_digits_u64_or(item, "count", 19, 99),
        dice: parse_dice(dice_str),
        salt: RocJson.get_string_or(item, "salt", ""),
        commit: RocJson.get_string_or(item, "commit", ""),
    }
}

## `3,1,6` back to dice; any value that is not a single digit becomes 0,
## which `restore` rejects.
parse_dice : Str -> List(U64)
parse_dice = |text| {
    bytes = Str.to_utf8(text)
    List.keep_if(List.map(bytes, |b| if b >= 48 and b <= 57 { (b - 48).to_u64() } else if b == 44 { 99 } else { 0 }), |d| d != 99)
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

# --- BLAKE3 ----------------------------------------------------------------

## The 32 digest bytes of BLAKE3.
blake3_bytes : List(U8) -> List(U8)
blake3_bytes = |bytes| Blake3.digest_bytes(bytes)

# --- Small helpers ---------------------------------------------------------

short_commit : Str -> Str
short_commit = |commit| RocText.text_of(List.take_first(Str.to_utf8(commit), 16))

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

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

rolled : Model
rolled = run(init(0), ["as p1", "roll salt-one-11", "as p2", "roll salt-two-22"])

line_at : List(Str), U64 -> Str
line_at = |lines, idx| List.get(lines, idx) ?? ""

## The face of p1's first die, and how many dice on the table show it.
first_face : U64
first_face = List.first(seat_at(rolled, 0).dice) ?? 1

first_count : U64
first_count = face_count(rolled, first_face)

## Plays whole rounds until one seat is left: every seat rolls, the seat on
## turn bids one more six than the table holds (or exactly as many when all
## dice show six), and the next seat calls.
play_out : Model, U64 -> Model
play_out = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else if model.phase == "roll" {
        r = U64.to_str(model.round)
        lines = List.fold(model.seats, [], |acc, s| if s.count > 0 and s.commit == "" { List.concat(acc, ["as ${s.name}", "roll salt-round-${r}"]) } else { acc })
        play_out(run(model, lines), fuel - 1)
    } else {
        bidder = seat_at(model, model.turn)
        caller = seat_at(model, next_alive(model, model.turn))
        sixes = face_count(model, 6)
        qty = if sixes < dice_in_play(model) { sixes + 1 } else { sixes }
        play_out(run(model, ["as ${bidder.name}", "bid ${U64.to_str(qty)} 6", "as ${caller.name}", "liar"]), fuel - 1)
    }
}

# BLAKE3 matches standard test vectors.
expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_bytes([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect List.len(blake3_bytes(Str.to_utf8("abc"))) == 32 and List.first(blake3_bytes(Str.to_utf8("abc"))) == Ok(100)

# Rolling needs a valid salt, a seat, and happens once per round.
expect run(init(0), ["roll short"]).last_msg == "ERROR: invalid_salt"
expect run(init(0), ["roll has space"]).last_msg == "ERROR: invalid_salt"
expect run(init(0), ["as spectator", "roll salt-one-11"]).last_msg == "ERROR: spectator_cannot_act"
expect run(init(0), ["roll salt-one-11", "roll salt-one-12"]).last_msg == "ERROR: already_rolled"
expect run(init(0), ["bid 1 1"]).last_msg == "ERROR: not_bidding"
expect run(init(0), ["as p9"]).last_msg == "ERROR: invalid_viewer"

# Each seat rolls five fair dice that follow from the seed and its salt, and
# commits to them; bidding opens once every seat has committed.
expect {
    p1 = seat_at(rolled, 0)
    p2 = seat_at(rolled, 1)
    rolled.phase == "bid"
    and rolled.turn == 0
    and List.len(p1.dice) == 5
    and List.all(List.concat(p1.dice, p2.dice), |d| d >= 1 and d <= 6)
    and p1.dice == roll_dice(0, 1, "p1", "salt-one-11", 5)
    and p1.commit == Blake3.hash_bytes(Str.to_utf8("salt-one-11|1|${dice_text(p1.dice)}"))
    and p2.commit == commitment("salt-two-22", 1, p2.dice)
    and Str.ends_with(rolled.last_msg, " BID p1 opens")
    and List.any(rolled.journal, |e| e == "p1 committed ${p1.commit}")
}
expect roll_dice(7, 1, "p1", "salt-one-11", 5) != roll_dice(0, 1, "p1", "salt-one-11", 5) or roll_dice(7, 2, "p1", "salt-one-11", 5) != roll_dice(0, 1, "p1", "salt-one-11", 5)
expect List.len(roll_dice(0, 1, "p1", "salt-one-11", 40)) == 40

# A seat sees its own dice and only counts for the others.
expect {
    own = "[${dice_text(seat_at(rolled, 0).dice)}]"
    other = "[${dice_text(seat_at(rolled, 1).dice)}]"
    Str.contains(line_at(projection(rolled, "p1"), 0), own)
    and !(Str.contains(line_at(projection(rolled, "p1"), 1), "["))
    and Str.contains(line_at(projection(rolled, "p2"), 1), other)
    and List.all(projection(rolled, "spectator"), |l| !(Str.contains(l, "[")))
    and line_at(projection(rolled, "spectator"), 0) == "p1: 5 dice committed ${short_commit(seat_at(rolled, 0).commit)}"
}

# Bids must come from the seat on turn and raise the last bid.
expect run(rolled, ["as p2", "bid 1 1"]).last_msg == "ERROR: not_your_turn p1 to act"
expect run(rolled, ["as p1", "bid 1 7"]).last_msg == "ERROR: face_must_be_1_to_6"
expect run(rolled, ["as p1", "bid 11 2"]).last_msg == "ERROR: quantity_must_be_1_to_10"
expect run(rolled, ["as p1", "liar"]).last_msg == "ERROR: no_bid_to_call"
expect run(rolled, ["as p1", "bid 2 3", "as p2", "bid 2 3"]).last_msg == "ERROR: bid_must_raise 2x3"
expect run(rolled, ["as p1", "bid 2 3", "as p2", "bid 1 6"]).last_msg == "ERROR: bid_must_raise 2x3"
expect {
    m = run(rolled, ["as p1", "bid 2 3", "as p2", "bid 2 4", "as p1", "bid 3 1"])
    m.last_msg == "BID p1 3x1 NEXT p2" and m.bid.qty == 3 and m.turn == 1
}

# A bid that holds costs the caller a die, and the caller opens the next round.
expect {
    m = run(rolled, ["as p1", "bid ${U64.to_str(first_count)} ${U64.to_str(first_face)}", "as p2", "liar"])
    m.phase == "roll"
    and m.round == 2
    and m.turn == 1
    and seat_at(m, 0).count == 5
    and seat_at(m, 1).count == 4
    and List.all(m.seats, |s| List.is_empty(s.dice) and s.commit == "")
    and List.any(m.journal, |e| e == "p1 reveals ${dice_text(seat_at(rolled, 0).dice)} salt=salt-one-11 ok")
    and List.any(m.journal, |e| e == "p2 reveals ${dice_text(seat_at(rolled, 1).dice)} salt=salt-two-22 ok")
}

# A bid that fails costs the bidder a die.
expect {
    m = run(rolled, ["as p1", "bid ${U64.to_str(first_count + 1)} ${U64.to_str(first_face)}", "as p2", "call"])
    first_count == 10 or (seat_at(m, 0).count == 4 and seat_at(m, 1).count == 5 and m.turn == 0)
}

# Dice changed after the commit show as a mismatch at the reveal.
expect {
    p2 = seat_at(rolled, 1)
    swapped = List.map(p2.dice, |d| if d == 6 { 1 } else { d + 1 })
    tampered = put_seat(rolled, 1, { ..p2, dice: swapped })
    m = run(tampered, ["as p1", "bid 1 1", "as p2", "liar"])
    List.any(m.journal, |e| Str.starts_with(e, "p2 reveals") and Str.ends_with(e, " mismatch"))
}

# A full game ends with one seat holding dice.
expect {
    m = play_out(rolled, 60)
    alive = List.keep_if(m.seats, |s| s.count > 0)
    m.phase == "over"
    and List.len(alive) == 1
    and m.winner != ""
    and List.any(m.journal, |e| e == "${m.winner} wins")
    and List.any(m.journal, |e| Str.ends_with(e, " is out"))
    and run(m, ["bid 1 1"]).last_msg == "ERROR: not_bidding"
}

# Three seats: the table grows, and out seats are skipped.
expect {
    m = play_out(run(init(3), ["seats 3"]), 120)
    List.len(m.seats) == 3 and m.phase == "over" and List.count_if(m.seats, |s| s.count > 0) == 1
}
expect run(init(0), ["seats 7"]).last_msg == "ERROR: seats_must_be_2_to_6"
expect run(rolled, ["seats 3"]).last_msg == "ERROR: seats_fixed_once_rolling_starts"
expect run(init(0), ["seats 4", "as p4"]).last_msg == "VIEWER p4"

# Records carry commitments and counts, never unrevealed dice.
expect {
    rec = records(rolled)
    !(Str.contains(rec, dice_text(seat_at(rolled, 0).dice))) and Str.contains(rec, seat_at(rolled, 0).commit) and !(Str.contains(rec, "salt-one-11"))
}

# A snapshot restores the same game, and junk restores a fresh one.
expect {
    m = run(rolled, ["as p1", "bid 2 3"])
    back = restore(snapshot(m))
    back == m and stdio_view(back) == stdio_view(m)
}
expect restore("not json") == init(0)
expect restore("{\"v\":\"LDICE1\",\"seats\":[{\"name\":\"p1\",\"count\":9}]}") == init(0)

# Text from a snapshot never carries terminal escapes into views.
expect {
    raw = snapshot({ ..rolled, last_msg: "hi \u(001b)[31mthere", journal: ["x \u(001b)[2J"] })
    !(Line.has_escape(stdio_view(restore(raw))))
}

# Reset keeps the seat count and the viewer.
expect {
    m = run(rolled, ["as p2", "reset"])
    m.phase == "roll" and m.viewer == "p2" and List.len(m.seats) == 2 and m.last_msg == "RESET liars-dice"
}

# Solo: the cpu seat rolls itself, `roll` with no salt picks one for p1,
# bidding opens with p1 to act, and neither the cpu dice nor either salt
# reaches the records or p1's view.
solo_rolled : Model
solo_rolled = run(init(0), ["solo", "roll"])

expect {
    rec = records(solo_rolled)
    solo_rolled.cpu
    and solo_rolled.phase == "bid"
    and solo_rolled.turn == 0
    and solo_rolled.viewer == "p1"
    and seat_at(solo_rolled, 1).commit != ""
    and seat_at(solo_rolled, 0).salt == "auto-p1-r1-s0"
    and !(Str.contains(rec, dice_text(seat_at(solo_rolled, 1).dice)))
    and !(Str.contains(rec, "cpu-p2-r1-s0"))
    and !(Str.contains(rec, "auto-p1-r1-s0"))
    and Str.contains(rec, "\"cpu\"")
    and Str.ends_with(line_at(projection(solo_rolled, "p1"), 1), "(cpu)")
    and !(Str.contains(line_at(projection(solo_rolled, "p1"), 1), "["))
    and !(Str.contains(stdio_view(solo_rolled), "cpu-p2-r1-s0"))
    and Str.contains(stdio_view(solo_rolled), "[Solo] [Roll] [Raise] [Liar] [Hint] [Next]")
    and run(solo_rolled, ["as p2"]).last_msg == "ERROR: cpu_seat_hidden"
    and run(solo_rolled, ["as p2"]).viewer == "p1"
}

# A human bid is answered by the cpu, and `raise` bids for the human and
# is answered too; `hint` only reports.
expect {
    answered = run(solo_rolled, ["bid 1 6"])
    raised = run(solo_rolled, ["raise"])
    hinted = run(solo_rolled, ["hint"])
    answered.phase == "bid" and answered.turn == 0 and answered.bid.qty == 2 and answered.viewer == "p1"
    and (raised.has_bid or raised.round > 1 or raised.phase == "over") and (raised.turn == 0 or raised.round > 1 or raised.phase == "over")
    and Str.contains(hinted.last_msg, "expected")
    and hinted.seats == solo_rolled.seats and hinted.phase == solo_rolled.phase and hinted.turn == solo_rolled.turn
    and Str.contains(run(answered, ["hint"]).last_msg, "expected")
}

# Three solo seats: both cpu seats roll, and reset keeps cpu mode and
# rolls them again while p1 is still to roll.
expect {
    m = run(init(0), ["seats 3", "solo", "roll"])
    reset = run(solo_rolled, ["reset"])
    List.len(m.seats) == 3 and m.phase == "bid" and m.turn == 0
    and seat_at(m, 1).commit != "" and seat_at(m, 2).commit != ""
    and reset.cpu and reset.phase == "roll" and reset.viewer == "p1" and seat_at(reset, 1).commit != ""
    and !(run(solo_rolled, ["solo"]).cpu)
}

## A whole solo game from p1's side: roll when rolling, call any bid the
## cpu makes, otherwise open at one six and let the cpu answer.
solo_play_out : Model, U64 -> Model
solo_play_out = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else if model.phase == "roll" {
        solo_play_out(run(model, ["roll"]), fuel - 1)
    } else if model.has_bid {
        solo_play_out(run(model, ["liar"]), fuel - 1)
    } else {
        solo_play_out(run(model, ["bid 1 6"]), fuel - 1)
    }
}

# A full solo game ends with a winner, and `next` deals another one with
# the next seed, cpu mode kept and the cpu seat already rolled.
expect {
    done = solo_play_out(solo_rolled, 100)
    again = run(done, ["next"])
    done.phase == "over" and done.winner != "" and done.cpu and done.viewer == "p1"
    and run(solo_rolled, ["next"]).last_msg == "ERROR: game_not_over"
    and again.cpu and again.phase == "roll" and again.round == 1 and again.seed == done.seed + 1
    and again.viewer == "p1" and seat_at(again, 1).commit != "" and seat_at(again, 0).commit == ""
    and List.all(again.seats, |s| s.count == 5)
}

# A solo snapshot restores the same game, cpu mode included; a snapshot
# from before cpu mode restores with it off.
expect {
    m = run(solo_rolled, ["bid 1 6"])
    back = restore(snapshot(m))
    legacy = restore("{\"v\":\"LDICE1\",\"viewer\":\"p1\",\"phase\":\"roll\",\"round\":1,\"turn\":0,\"has_bid\":false,\"bid_seat\":0,\"bid_qty\":0,\"bid_face\":0,\"winner\":\"\",\"seed\":0,\"steps\":0,\"last_msg\":\"READY\",\"journal\":[],\"seats\":[{\"name\":\"p1\",\"count\":5,\"dice\":\"\",\"salt\":\"\",\"commit\":\"\"},{\"name\":\"p2\",\"count\":5,\"dice\":\"\",\"salt\":\"\",\"commit\":\"\"}]}")
    back == m and back.cpu and snapshot(back) == snapshot(m)
    and !(legacy.cpu) and legacy.phase == "roll" and List.len(legacy.seats) == 2
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Regression (P4-I4): difficulty scales emitted app_result.score (hard > normal > easy)
# and persists across snapshot/restore while normal snapshots omit the difficulty field.
expect {
    won = play_out(rolled, 60)
    w_easy = update(won, 1, "difficulty easy")
    w_norm = won
    w_hard = update(won, 1, "difficulty hard")
    winner_dice = List.fold(won.seats, 0, |acc, s| if s.name == won.winner { s.count } else { acc })
    base = winner_dice * 100 + won.round * 10
    s_easy = Cohort.difficulty_score_bonus(base, "easy")
    s_norm = Cohort.difficulty_score_bonus(base, "normal")
    s_hard = Cohort.difficulty_score_bonus(base, "hard")
    won.phase == "over"
        and base > 0
        and s_hard > s_norm
        and s_norm > s_easy
        and Str.contains(records(w_easy), "\"score\":${U64.to_str(s_easy)}")
        and Str.contains(records(w_norm), "\"score\":${U64.to_str(s_norm)}")
        and Str.contains(records(w_hard), "\"score\":${U64.to_str(s_hard)}")
        and !Str.contains(snapshot(w_norm), "\"difficulty\"")
        and restore(snapshot(w_easy)) == w_easy
        and restore(snapshot(w_norm)) == w_norm
        and restore(snapshot(w_hard)) == w_hard
}

# Regression (P4-I5): forged 6-dice seat in phase == "over" is rejected by restore,
# and insane/expert difficulties use strict CPU bluff-calling thresholds (<= 5).
expect {
    forged_over = "{\"v\":\"LDICE1\",\"viewer\":\"p1\",\"phase\":\"over\",\"round\":1,\"turn\":0,\"has_bid\":false,\"bid_seat\":0,\"bid_qty\":0,\"bid_face\":0,\"winner\":\"p1\",\"seed\":0,\"steps\":1,\"last_msg\":\"WIN\",\"journal\":[],\"seats\":[{\"name\":\"p1\",\"count\":5,\"dice\":\"1,2,3,4,5,6\",\"salt\":\"salt-one-11\",\"commit\":\"\"},{\"name\":\"p2\",\"count\":0,\"dice\":\"1\",\"salt\":\"salt-two-22\",\"commit\":\"\"}]}"
    bidding = { ..rolled, turn: 1, viewer: "p2", has_bid: Bool.True, bid: { seat: 0, qty: 4, face: 6 } }
    restore(forged_over) == init(0)
        and cpu_slack("easy") == 20
        and cpu_slack("normal") == 10
        and cpu_slack("hard") <= 5
        and cpu_slack("insane") <= 5
        and cpu_slack("expert") <= 5
        and cpu_slack("insane") <= cpu_slack("hard")
        and cpu_slack("expert") <= cpu_slack("hard")
        and cpu_bid_or_call({ ..bidding, difficulty: "insane" }).phase == "roll"
        and cpu_bid_or_call({ ..bidding, difficulty: "expert" }).phase == "roll"
}

# Holding public commitments constant, another private roll cannot alter
# the local/spectator projection. Duplicate seat identities and direct
# solo-CPU requests fail closed even when input validation is bypassed.
expect {
    other = seat_at(rolled, 1)
    first = List.get(other.dice, 0) ?? 0
    altered = put_seat(rolled, 1, { ..other, dice: List.prepend(List.drop_first(other.dice, 1), if first == 6 { 1 } else { 6 }) })
    ambiguous = put_seat(rolled, 1, { ..other, name: "p1" })
    projection(rolled, "p1") == projection(altered, "p1")
        and projection(rolled, "spectator") == projection(altered, "spectator")
        and projection(rolled, "p2") != projection(altered, "p2")
        and List.all(projection(rolled, "invalid"), |line| !Str.contains(line, "["))
        and List.all(projection(ambiguous, "p1"), |line| !Str.contains(line, "["))
        and List.all(projection(solo_rolled, "p2"), |line| !Str.contains(line, "["))
}
