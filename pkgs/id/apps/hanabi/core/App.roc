import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import hidden.HiddenView
import lib.RocText
import lib.RocList
import primitives.Cohort

## hanabi: cooperative Hanabi for 2 to 5 seats with the inverse projection.
##
## Hidden-information game suite (#21455). Pure and deterministic: the deck is
## shuffled from the world seed, so the same commands give the same game on
## every platform.
##
## - The deck has five colours (red, yellow, green, blue, white), each with
##   three 1s, two 2s, two 3s, two 4s and one 5. Two or three seats hold five
##   cards each; four or five seats hold four.
## - On your turn you either `hint <seat> <colour|number>` (costs a clue token
##   and must touch at least one card), `play <slot>` or `discard <slot>`
##   (gains a clue token back, not allowed at eight).
## - A play that continues its colour's firework scores; finishing a firework
##   with a 5 also returns a clue token. A play that does not fit burns a fuse,
##   and the third burnt fuse ends the game.
## - Once the deck runs out, every seat takes one more turn. The score is the
##   sum of the fireworks, 25 at most.
## - `solo` (or `cpu on`) makes every seat except p1 a CPU partner: after
##   p1 acts, CPU seats take their turns inside the same update, using only
##   their own hint marks for their own hand. `next` starts the next game
##   (seed + 1, same seats and CPU setting) once a game is over, and the
##   final score carries a grade (25 legendary, 20+ great, and so on).
##   `suggest` names a move for the seat on turn (the CPU judgement:
##   play what your marks prove, hint a playable or critical card, else
##   discard the useless or oldest unknown) and `auto` makes it, so the
##   [Auto] button plays a whole game. `rematch` starts seed + 1 with
##   the same seats and CPU setting at any time, `play1`..`play5` and
##   `discard1`..`discard5` are slot aliases, and the view warns about
##   the last fuse, empty/full clues, a low deck and the best score
##   still reachable after critical discards. CPU partners also hint to
##   save a critical card (a 5, or the last copy of a needed card).
## - Every view is a projection for one viewer (`as p1`, `as spectator`). A
##   seat sees every hand except its own; its own cards show only what hints
##   told it. Records carry the fireworks, discards, tokens and journal, never
##   a hand.

HandCard : { card : U64, color_known : Bool, number_known : Bool }

Model : {
    difficulty : Str,
    hands : List(List(HandCard)),
    deck : List(U64),
    stacks : List(U64),
    discards : List(U64),
    clues : U64,
    fuses : U64,
    turn : U64,
    last_round : Bool,
    turns_left : U64,
    phase : Str,
    viewer : Str,
    seed : U64,
    journal : List(Str),
    steps : U64,
    cpu : Bool,
    last_msg : Str,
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

deck_size : U64
deck_size = 50

max_clues : U64
max_clues = 8

max_fuses : U64
max_fuses = 3

colour_letters : List(Str)
colour_letters = ["R", "Y", "G", "B", "W"]

colour_names : List(Str)
colour_names = ["red", "yellow", "green", "blue", "white"]

## The number on each of a colour's ten cards.
numbers : List(U64)
numbers = [1, 1, 1, 2, 2, 3, 3, 4, 4, 5]

card_colour : U64 -> U64
card_colour = |card| card / 10

card_number : U64 -> U64
card_number = |card| List.get(numbers, card % 10) ?? 0

card_text : U64 -> Str
card_text = |card| "${List.get(colour_letters, card_colour(card)) ?? "?"}${U64.to_str(card_number(card))}"

hand_size : U64 -> U64
hand_size = |n| if n <= 3 { 5 } else { 4 }

seat_name : U64 -> Str
seat_name = |i| "p${U64.to_str(i + 1)}"

seat_index : Str -> Try(U64, [NotSeat])
seat_index = |name| {
    bytes = Str.to_utf8(name)
    if List.len(bytes) == 2 and List.get(bytes, 0) == Ok(112) {
        d = (List.get(bytes, 1) ?? 0).to_u64()
        if d >= 49 and d <= 53 { Ok(d - 49) } else { Err(NotSeat) }
    } else {
        Err(NotSeat)
    }
}

# --- Setup -----------------------------------------------------------------

## The 50 cards in an order fixed by the seed: each step takes a card at a
## pseudo-random position of what is left.
shuffled : U64 -> List(U64)
shuffled = |seed| shuffle_from(RocList.indices(deck_size), [], Rng.step(seed + 1))

shuffle_from : List(U64), List(U64), U64 -> List(U64)
shuffle_from = |left, acc, rng| {
    n = List.len(left)
    if n == 0 {
        acc
    } else {
        idx = rng % n
        card = List.get(left, idx) ?? 0
        rest = List.concat(List.take_first(left, idx), List.drop_first(left, idx + 1))
        shuffle_from(rest, List.append(acc, card), Rng.step(rng))
    }
}

new_game : U64, U64 -> Model
new_game = |seed, n| {
    deck = shuffled(seed)
    size = hand_size(n)
    hands = List.map(RocList.indices(n), |i| List.map(List.sublist(deck, { start: i * size, len: size }), |c| { card: c, color_known: Bool.False, number_known: Bool.False }))
    {
        difficulty: "normal",
        hands: hands,
        deck: List.drop_first(deck, n * size),
        stacks: [0, 0, 0, 0, 0],
        discards: [],
        clues: max_clues,
        fuses: 0,
        turn: 0,
        last_round: Bool.False,
        turns_left: 0,
        phase: "play",
        viewer: "p1",
        seed: seed,
        journal: [],
        steps: 0,
        cpu: Bool.False,
        last_msg: "READY hanabi seats=${U64.to_str(n)} viewer=p1 turn=p1",
    }
}

init : U64 -> Model
init = |seed| new_game(seed, 2)

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: [Solo] cpu partners | [Suggest] name a move | [Auto] make it | hint <seat> <colour|1-5> | play <slot> (or play1..play5) | discard <slot> (or discard1..discard5) | seats <2-5> | cpu on|off | as p1..p5|spectator | [Next] after game over | [Rematch] seed+1 any time | [Reset] same deal | help | quit. Build all fireworks to 5 (25); 3 burnt fuses ends it"

# --- Command dispatch ------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "seats" => handle_seats(model, arg(cmd.args, 0))
        "hint" => handle_hint(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "clue" => handle_hint(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "play" => handle_play(model, arg(cmd.args, 0))
        "play1" => handle_play(model, "1")
        "play2" => handle_play(model, "2")
        "play3" => handle_play(model, "3")
        "play4" => handle_play(model, "4")
        "play5" => handle_play(model, "5")
        "discard" => handle_discard(model, arg(cmd.args, 0))
        "discard1" => handle_discard(model, "1")
        "discard2" => handle_discard(model, "2")
        "discard3" => handle_discard(model, "3")
        "discard4" => handle_discard(model, "4")
        "discard5" => handle_discard(model, "5")
        "suggest" => handle_suggest(model)
        "auto" => handle_auto(model)
        "rematch" => handle_rematch(model)
        "reset" => {
            fresh = new_game(model.seed, List.len(model.hands))
            { ..fresh, cpu: model.cpu, viewer: if model.cpu { "p1" } else { model.viewer }, last_msg: "RESET hanabi" }
        }
        "next" => handle_next(model)
        "solo" => handle_cpu(model, "on")
        "cpu" => handle_cpu(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE hanabi" }
        _ => fail(model, "unknown_command ${cmd.command}")
    }
    # In solo mode the CPU seats answer inside the same update: after p1
    # acts (or solo is switched on mid-game) they take their turns until
    # it is p1 again or the game is over.
    stepped = if next.cpu and next.phase == "play" and next.turn != 0 and List.any(["hint", "clue", "play", "play1", "play2", "play3", "play4", "play5", "discard", "discard1", "discard2", "discard3", "discard4", "discard5", "auto", "solo", "cpu"], |c| c == cmd.command) {
        run_cpu(next, 10)
    } else {
        next
    }
    if cmd.command == "" {
        stepped
    } else {
        { ..stepped, steps: stepped.steps + 1 }
    }
}

fail : Model, Str -> Model
fail = |model, reason| { ..model, last_msg: "ERROR: ${reason}" }

handle_as : Model, Str -> Model
handle_as = |model, who| {
    ok = who == "spectator" or (match seat_index(who) {
        Ok(i) => i < List.len(model.hands)
        Err(_) => Bool.False
    })
    if ok { { ..model, viewer: who, last_msg: "VIEWER ${who}" } } else { fail(model, "invalid_viewer") }
}

handle_seats : Model, Str -> Model
handle_seats = |model, text| {
    n = RocText.digits_u64_or(text, 19, 0)
    if !(List.is_empty(model.journal)) {
        fail(model, "seats_fixed_once_play_starts")
    } else if n < 2 or n > 5 {
        fail(model, "seats_must_be_2_to_5")
    } else {
        fresh = new_game(model.seed, n)
        keep = model.viewer == "spectator" or (match seat_index(model.viewer) {
            Ok(i) => i < n
            Err(_) => Bool.False
        })
        { ..fresh, cpu: model.cpu, viewer: if model.cpu { "p1" } else if keep { model.viewer } else { "p1" }, steps: model.steps, last_msg: "SEATS ${U64.to_str(n)}" }
    }
}

## Checks that the viewer is the seat on turn in a running game.
acting : Model -> Try(U64, [Refused(Str)])
acting = |model| {
    if model.phase != "play" {
        Err(Refused("game_over"))
    } else if model.viewer != seat_name(model.turn) {
        Err(Refused("not_your_turn ${seat_name(model.turn)} to act"))
    } else {
        Ok(model.turn)
    }
}

handle_hint : Model, Str, Str -> Model
handle_hint = |model, target_text, value| {
    match acting(model) {
        Err(Refused(reason)) => fail(model, reason)
        Ok(me) => {
            match seat_index(target_text) {
                Err(_) => fail(model, "invalid_seat")
                Ok(target) =>
                    if target >= List.len(model.hands) {
                        fail(model, "invalid_seat")
                    } else if target == me {
                        fail(model, "cannot_hint_yourself")
                    } else if model.clues == 0 {
                        fail(model, "no_clue_tokens")
                    } else {
                        match parse_hint(value) {
                            Err(_) => fail(model, "hint_must_be_a_colour_or_1_to_5")
                            Ok(hint) => {
                                hand = hand_at(model, target)
                                touched = List.keep_if(List.map_with_index(hand, |c, i| if matches(c.card, hint) { i + 1 } else { 0 }), |s| s > 0)
                                if List.is_empty(touched) {
                                    fail(model, "hint_touches_no_card")
                                } else {
                                    marked = List.map(hand, |c| {
                                        if !(matches(c.card, hint)) {
                                            c
                                        } else if hint.is_colour {
                                            { ..c, color_known: Bool.True }
                                        } else {
                                            { ..c, number_known: Bool.True }
                                        }
                                    })
                                    slots = Str.join_with(List.map(touched, |s| U64.to_str(s)), ",")
                                    entry = "${seat_name(me)} hints ${seat_name(target)} ${hint.label}: slots ${slots}"
                                    hinted = { ..put_hand(model, target, marked), clues: model.clues - 1 }
                                    end_turn({ ..hinted, journal: List.append(hinted.journal, entry) }, "HINT ${seat_name(target)} ${hint.label} slots=${slots}")
                                }
                            }
                        }
                    }
            }
        }
    }
}

Hint : { is_colour : Bool, value : U64, label : Str }

parse_hint : Str -> Try(Hint, [Invalid])
parse_hint = |text| {
    by_name = List.find_first(List.map_with_index(colour_names, |name, i| { name: name, index: i }), |e| e.name == text or (Str.count_utf8_bytes(text) == 1 and Str.starts_with(e.name, text)))
    match by_name {
        Ok(e) => Ok({ is_colour: Bool.True, value: e.index, label: e.name })
        Err(_) => {
            n = RocText.digits_u64_or(text, 19, 0)
            if n >= 1 and n <= 5 { Ok({ is_colour: Bool.False, value: n, label: "${U64.to_str(n)}s" }) } else { Err(Invalid) }
        }
    }
}

matches : U64, Hint -> Bool
matches = |card, hint| if hint.is_colour { card_colour(card) == hint.value } else { card_number(card) == hint.value }

## Takes the card in `slot` (counted from 1) out of the acting seat's hand.
take_slot : Model, U64, Str -> Try({ me : U64, card : U64, rest : List(HandCard) }, [Refused(Str)])
take_slot = |model, me, slot_text| {
    hand = hand_at(model, me)
    slot = RocText.digits_u64_or(slot_text, 19, 0)
    if slot < 1 or slot > List.len(hand) {
        Err(Refused("slot_must_be_1_to_${U64.to_str(List.len(hand))}"))
    } else {
        picked = List.get(hand, slot - 1) ?? { card: 0, color_known: Bool.False, number_known: Bool.False }
        Ok({ me: me, card: picked.card, rest: List.concat(List.take_first(hand, slot - 1), List.drop_first(hand, slot)) })
    }
}

handle_play : Model, Str -> Model
handle_play = |model, slot_text| {
    taken = match acting(model) {
        Err(e) => Err(e)
        Ok(me) => take_slot(model, me, slot_text)
    }
    match taken {
        Err(Refused(reason)) => fail(model, reason)
        Ok(t) => {
            colour = card_colour(t.card)
            top = List.get(model.stacks, colour) ?? 0
            drawn = draw(put_hand(model, t.me, t.rest), t.me)
            if card_number(t.card) == top + 1 {
                stacks = List.map_with_index(drawn.stacks, |s, i| if i == colour { top + 1 } else { s })
                bonus = if top + 1 == 5 and drawn.clues < max_clues { 1 } else { 0 }
                entry = "${seat_name(t.me)} plays ${card_text(t.card)}"
                played = { ..drawn, stacks: stacks, clues: drawn.clues + bonus, journal: List.append(drawn.journal, entry) }
                if List.all(stacks, |s| s == 5) {
                    finish(played, "PLAYED ${card_text(t.card)}", "all fireworks complete")
                } else {
                    end_turn(played, "PLAYED ${card_text(t.card)} score=${U64.to_str(score(played))}")
                }
            } else {
                fuses = drawn.fuses + 1
                entry = "${seat_name(t.me)} misplays ${card_text(t.card)}, fuse ${U64.to_str(fuses)} of 3"
                burnt = { ..drawn, fuses: fuses, discards: List.append(drawn.discards, t.card), journal: List.append(drawn.journal, entry) }
                if fuses >= max_fuses {
                    finish(burnt, "MISPLAYED ${card_text(t.card)}", "the third fuse burnt")
                } else {
                    end_turn(burnt, "MISPLAYED ${card_text(t.card)} fuses=${U64.to_str(fuses)}")
                }
            }
        }
    }
}

handle_discard : Model, Str -> Model
handle_discard = |model, slot_text| {
    taken = match acting(model) {
        Err(e) => Err(e)
        Ok(me) => if model.clues >= max_clues { Err(Refused("clue_tokens_full")) } else { take_slot(model, me, slot_text) }
    }
    match taken {
        Err(Refused(reason)) => fail(model, reason)
        Ok(t) => {
            drawn = draw(put_hand(model, t.me, t.rest), t.me)
            entry = "${seat_name(t.me)} discards ${card_text(t.card)}"
            dropped = { ..drawn, clues: drawn.clues + 1, discards: List.append(drawn.discards, t.card), journal: List.append(drawn.journal, entry) }
            end_turn(dropped, "DISCARDED ${card_text(t.card)} clues=${U64.to_str(dropped.clues)}")
        }
    }
}

## Draws the top card of the deck into a seat's hand, if any is left. The
## draw that empties the deck starts the last round: every seat, the drawer
## included, gets one more turn.
draw : Model, U64 -> Model
draw = |model, seat| match List.first(model.deck) {
    Err(_) => model
    Ok(card) => {
        hand = List.append(hand_at(model, seat), { card: card, color_known: Bool.False, number_known: Bool.False })
        moved = { ..put_hand(model, seat, hand), deck: List.drop_first(model.deck, 1) }
        if List.is_empty(moved.deck) {
            { ..moved, last_round: Bool.True, turns_left: List.len(model.hands) + 1, journal: List.append(moved.journal, "the deck is empty: one more turn each") }
        } else {
            moved
        }
    }
}

end_turn : Model, Str -> Model
end_turn = |model, msg| {
    left = if model.last_round and model.turns_left > 0 { model.turns_left - 1 } else { model.turns_left }
    if model.last_round and left == 0 {
        finish({ ..model, turns_left: 0 }, msg, "the last round ended")
    } else {
        next = (model.turn + 1) % List.len(model.hands)
        { ..model, turns_left: left, turn: next, last_msg: "${msg} NEXT ${seat_name(next)}" }
    }
}

finish : Model, Str, Str -> Model
finish = |model, msg, why| {
    total = score(model)
    {
        ..model,
        phase: "over",
        journal: List.append(model.journal, "game over, ${why}: score ${U64.to_str(total)}"),
        last_msg: "${msg} OVER score=${U64.to_str(total)} grade=${grade(total)} [Next] next game [Rematch] seed+1",
    }
}

score : Model -> U64
score = |model| List.fold(model.stacks, 0, |acc, x| acc + x)

## The standard Hanabi rating bands for a final score.
grade : U64 -> Str
grade = |total| {
    if total >= 25 {
        "legendary"
    } else if total >= 20 {
        "great"
    } else if total >= 15 {
        "good"
    } else if total >= 10 {
        "okay"
    } else if total >= 5 {
        "poor"
    } else {
        "horrible"
    }
}

hand_at : Model, U64 -> List(HandCard)
hand_at = |model, idx| List.get(model.hands, idx) ?? []

put_hand : Model, U64, List(HandCard) -> Model
put_hand = |model, idx, hand| { ..model, hands: List.map_with_index(model.hands, |h, i| if i == idx { hand } else { h }) }

handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        fail(model, "game_not_over")
    } else {
        fresh = new_game(model.seed + 1, List.len(model.hands))
        { ..fresh, cpu: model.cpu, viewer: if model.cpu { "p1" } else { model.viewer }, steps: model.steps, last_msg: "NEXT hanabi seed=${U64.to_str(model.seed + 1)}" }
    }
}

handle_cpu : Model, Str -> Model
handle_cpu = |model, arg_text| {
    if arg_text == "on" {
        { ..model, cpu: Bool.True, viewer: "p1", last_msg: "SOLO cpu partners on, you are p1" }
    } else if arg_text == "off" {
        { ..model, cpu: Bool.False, last_msg: "CPU off" }
    } else {
        fail(model, "cpu_must_be_on_or_off")
    }
}

## The suggested move for the seat on turn, in words. Uses the CPU
## judgement, so it reads only that seat's hint marks for its own hand.
handle_suggest : Model -> Model
handle_suggest = |model| {
    match acting(model) {
        Err(Refused(reason)) => fail(model, reason)
        Ok(me) => {
            choice = cpu_choose(model, me)
            text = match choice.kind {
                "play" => "play ${U64.to_str(choice.slot)} (your marks prove it scores)"
                "hint" => "hint ${seat_name(choice.target)} ${choice.value}"
                "discard" => "discard ${U64.to_str(choice.slot)} (useless or oldest unknown)"
                _ => "no move available"
            }
            { ..model, last_msg: "SUGGEST ${text} - [Auto] makes it" }
        }
    }
}

## Make the suggested move for the seat on turn.
handle_auto : Model -> Model
handle_auto = |model| {
    match acting(model) {
        Err(Refused(reason)) => fail(model, reason)
        Ok(me) => {
            choice = cpu_choose(model, me)
            moved = match choice.kind {
                "play" => handle_play(model, U64.to_str(choice.slot))
                "hint" => handle_hint(model, seat_name(choice.target), choice.value)
                "discard" => handle_discard(model, U64.to_str(choice.slot))
                _ => fail(model, "no_move_available")
            }
            { ..moved, last_msg: "AUTO ${moved.last_msg}" }
        }
    }
}

## A fresh game at seed + 1, same seats and CPU setting, at any time.
handle_rematch : Model -> Model
handle_rematch = |model| {
    fresh = new_game(model.seed + 1, List.len(model.hands))
    { ..fresh, cpu: model.cpu, viewer: if model.cpu { "p1" } else { model.viewer }, steps: model.steps, last_msg: "REMATCH hanabi seed=${U64.to_str(model.seed + 1)}" }
}

# --- CPU partners ----------------------------------------------------------
#
# Fair play: a CPU seat decides from the same information a human seat has.
# For its own hand it may use only the hint marks (`color_known` /
# `number_known`); the card behind a mark is read only where the mark says
# the seat was told that fact. Other hands are seen in full, as any seat
# sees them. Moves go through the ordinary hint/play/discard handlers, so
# clue, fuse and last-round rules apply unchanged.

stack_at : Model, U64 -> U64
stack_at = |model, colour| List.get(model.stacks, colour) ?? 0

## A card another seat holds that would score if played now.
playable_actual : Model, U64 -> Bool
playable_actual = |model, card| card_number(card) == stack_at(model, card_colour(card)) + 1

## A card in the CPU seat's own hand that its hint marks prove playable:
## colour and number both known and next on that stack, or the number known
## and every stack waiting for that number.
known_playable : Model, HandCard -> Bool
known_playable = |model, c| {
    if c.color_known and c.number_known {
        card_number(c.card) == stack_at(model, card_colour(c.card)) + 1
    } else if c.number_known {
        List.all(model.stacks, |s| s + 1 == card_number(c.card))
    } else {
        Bool.False
    }
}

## A card its hint marks prove useless: already past on its stack (a
## duplicate of a card already played), a duplicate of another fully known
## card in the same hand, or a known colour whose firework is finished.
known_useless : Model, List(HandCard), HandCard -> Bool
known_useless = |model, hand, c| {
    past = if c.color_known and c.number_known {
        stack_at(model, card_colour(c.card)) >= card_number(c.card)
    } else if c.number_known {
        List.all(model.stacks, |s| s >= card_number(c.card))
    } else if c.color_known {
        stack_at(model, card_colour(c.card)) == 5
    } else {
        Bool.False
    }
    duplicate = c.color_known and c.number_known and List.count_if(hand, |o| o.color_known and o.number_known and card_colour(o.card) == card_colour(c.card) and card_number(o.card) == card_number(c.card)) > 1
    past or duplicate
}

## The slot (from 1) of the first card passing `keep`, or 0 for none.
first_slot : List(HandCard), (HandCard -> Bool) -> U64
first_slot = |hand, keep| {
    found = List.find_first(List.map_with_index(hand, |c, i| { held: c, slot: i + 1 }), |e| keep(e.held))
    match found {
        Ok(e) => e.slot
        Err(_) => 0
    }
}

## Which fact to hint about a card: the number first (a known number can
## prove a play on its own), then the colour.
hint_value : HandCard -> Str
hint_value = |c| {
    if !c.number_known {
        U64.to_str(card_number(c.card))
    } else if !c.color_known {
        List.get(colour_names, card_colour(c.card)) ?? "red"
    } else {
        U64.to_str(card_number(c.card))
    }
}

## Copies of one number in a colour: three 1s, two each of 2-4, one 5.
copies_total : U64 -> U64
copies_total = |number| if number == 1 { 3 } else if number == 5 { 1 } else { 2 }

discarded_count : Model, U64, U64 -> U64
discarded_count = |model, colour, number| List.count_if(model.discards, |c| card_colour(c) == colour and card_number(c) == number)

## A card another seat holds whose loss caps its firework: still needed
## (above the stack) and either a 5 or the last surviving copy.
critical_actual : Model, U64 -> Bool
critical_actual = |model, card| {
    number = card_number(card)
    number > stack_at(model, card_colour(card))
    and (number == 5 or discarded_count(model, card_colour(card), number) + 1 >= copies_total(number))
}

## Whether a card is worth a hint of the given kind: it would score now
## ("playable"), losing it caps a firework ("save"), or anything ("any").
## Already fully known cards are never worth hinting.
hint_worthy : Model, HandCard, Str -> Bool
hint_worthy = |model, c, mode| {
    if mode == "any" {
        Bool.True
    } else if c.color_known and c.number_known {
        Bool.False
    } else if mode == "playable" {
        playable_actual(model, c.card)
    } else if mode == "save" {
        critical_actual(model, c.card)
    } else {
        Bool.True
    }
}

## Finds a hint for another seat, p1 first, then the following seats.
hint_search : Model, U64, Str, U64 -> { found : Bool, target : U64, value : Str }
hint_search = |model, me, mode, tries| {
    n = List.len(model.hands)
    if tries > n {
        { found: Bool.False, target: me, value: "" }
    } else {
        target = if tries == 0 { 0 } else { (me + tries) % n }
        pick = List.find_first(hand_at(model, target), |c| hint_worthy(model, c, mode))
        if target == me {
            hint_search(model, me, mode, tries + 1)
        } else {
            match pick {
                Ok(c) => { found: Bool.True, target: target, value: hint_value(c) }
                Err(_) => hint_search(model, me, mode, tries + 1)
            }
        }
    }
}

## The CPU move, in order: play a card known playable; hint p1 (or the
## next seat) about a playable card, then about a critical card worth
## saving; discard a known-useless card, else the oldest unknown card
## (never a known 5 while anything else can go); hint anything. The
## last branches keep a legal move available at full clue tokens
## (hint) and at none (discard).
cpu_choose : Model, U64 -> { kind : Str, slot : U64, target : U64, value : Str }
cpu_choose = |model, me| {
    hand = hand_at(model, me)
    play_slot = first_slot(hand, |c| known_playable(model, c))
    if play_slot > 0 {
        { kind: "play", slot: play_slot, target: me, value: "" }
    } else {
        hint = hint_search(model, me, "playable", 0)
        save = hint_search(model, me, "save", 0)
        if model.clues > 0 and hint.found {
            { kind: "hint", slot: 0, target: hint.target, value: hint.value }
        } else if model.clues > 0 and save.found {
            { kind: "hint", slot: 0, target: save.target, value: save.value }
        } else {
            useless = first_slot(hand, |c| known_useless(model, hand, c))
            unknown = first_slot(hand, |c| !c.color_known and !c.number_known)
            discard_slot = if useless > 0 { useless } else { unknown }
            if model.clues < max_clues and discard_slot > 0 {
                { kind: "discard", slot: discard_slot, target: me, value: "" }
            } else {
                any_hint = hint_search(model, me, "any", 0)
                safe = first_slot(hand, |c| !(c.number_known and card_number(c.card) == 5))
                if model.clues > 0 and any_hint.found {
                    { kind: "hint", slot: 0, target: any_hint.target, value: any_hint.value }
                } else if !(List.is_empty(hand)) {
                    { kind: "discard", slot: if safe > 0 { safe } else { 1 }, target: me, value: "" }
                } else {
                    { kind: "pass", slot: 0, target: me, value: "" }
                }
            }
        }
    }
}

## One CPU turn, routed through the ordinary handlers with the viewer set
## to the CPU seat, then handed back to p1.
cpu_step : Model -> Model
cpu_step = |model| {
    me = model.turn
    mine = { ..model, viewer: seat_name(me) }
    choice = cpu_choose(model, me)
    stepped = match choice.kind {
        "play" => handle_play(mine, U64.to_str(choice.slot))
        "hint" => handle_hint(mine, seat_name(choice.target), choice.value)
        "discard" => handle_discard(mine, U64.to_str(choice.slot))
        _ => model
    }
    { ..stepped, viewer: "p1" }
}

## CPU turns until it is p1 again or the game is over. A step that adds
## nothing to the journal made no legal move, so stop rather than spin.
run_cpu : Model, U64 -> Model
run_cpu = |model, fuel| {
    if fuel == 0 or model.phase != "play" or model.turn == 0 {
        model
    } else {
        stepped = cpu_step(model)
        if List.len(stepped.journal) == List.len(model.journal) {
            stepped
        } else {
            run_cpu(stepped, fuel - 1)
        }
    }
}

## The best final score still reachable: a colour caps below 5 once
## every copy of a needed number has been discarded.
colour_cap : Model, U64, U64 -> U64
colour_cap = |model, colour, number| {
    if number > 5 {
        5
    } else if number > stack_at(model, colour) and discarded_count(model, colour, number) >= copies_total(number) {
        number - 1
    } else {
        colour_cap(model, colour, number + 1)
    }
}

max_score : Model -> U64
max_score = |model| List.fold(RocList.indices(5), 0, |acc, colour| acc + colour_cap(model, colour, 1))

goal_line : Model -> Str
goal_line = |model| "goal: build all five fireworks to 5 (25); 3 burnt fuses ends it; ending now scores ${U64.to_str(score(model))} (${grade(score(model))})"

buttons_line : Str
buttons_line = "buttons: [Solo] [Suggest] [Auto] [Next] [Rematch] [Reset] [Help]"

## Live warnings: the table states a player must not blunder into.
warning_line : Model -> Str
warning_line = |model| {
    best = max_score(model)
    parts = List.concat(
        List.concat(
            if model.fuses == 2 and model.phase == "play" { ["WARNING one fuse left: a misplay ends the game"] } else { [] },
            if model.clues == 0 and model.phase == "play" { ["no clue tokens: play or discard to earn one"] } else if model.clues >= max_clues and model.phase == "play" { ["clue tokens full: discard is refused, hint or play"] } else { [] },
        ),
        List.concat(
            if model.last_round and model.phase == "play" { ["last round: ${U64.to_str(model.turns_left)} turns left"] } else if List.len(model.deck) <= 5 and model.phase == "play" { ["deck low: ${U64.to_str(List.len(model.deck))} cards left"] } else { [] },
            if best < 25 { ["max score now ${U64.to_str(best)}/25: a needed card is gone"] } else { [] },
        ),
    )
    if List.is_empty(parts) { "table: score ${U64.to_str(score(model))}/25, max still 25" } else { Str.join_with(parts, " | ") }
}

# --- Projection ------------------------------------------------------------

## What a hinted card in your own hand shows: the colour letter or `?`, then
## the number or `?`.
known_text : HandCard -> Str
known_text = |c| {
    colour = if c.color_known { List.get(colour_letters, card_colour(c.card)) ?? "?" } else { "?" }
    number = if c.number_known { U64.to_str(card_number(c.card)) } else { "?" }
    "${colour}${number}"
}

## Another seat's card as you see it: the card, with the hints its holder has
## marked in brackets.
seen_text : HandCard -> Str
seen_text = |c| {
    marks = known_text(c)
    if marks == "??" { card_text(c.card) } else { "${card_text(c.card)}(${marks})" }
}

## The lines one viewer may see: every hand but its own, and its own as hints.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    seat_count = List.len(model.hands)
    seat = seat_index(viewer) ?? seat_count
    own_hints = if seat < seat_count { List.map(hand_at(model, seat), known_text) } else { [] }
    # The local spectator's all-hands view is an explicit game rule, not
    # the fallback for an invalid or out-of-range seat. The typed projection
    # removes the unhinted private card values before formatting.
    projected = if viewer == "spectator" {
        HiddenView.by_visibility(0, List.repeat(Bool.True, seat_count), model.hands)
    } else {
        HiddenView.others_only(seat, model.hands)
    }
    List.map_with_index(projected, |hand, i| {
        name = seat_name(i)
        cards = match hand {
            Visible(values) => List.map(values, seen_text)
            Redacted(count) => if i == seat { own_hints } else { List.repeat("??", count) }
        }
        whose = if i == seat { " (you)" } else { "" }
        "${name}${whose}: ${Str.join_with(cards, " ")}"
    })
}

fireworks_line : Model -> Str
fireworks_line = |model| Str.join_with(List.map_with_index(model.stacks, |s, i| "${List.get(colour_letters, i) ?? "?"}${U64.to_str(s)}"), " ")

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "over" } else { "turn=${seat_name(model.turn)}" }
    cpu_tag = if model.cpu { " cpu=on" } else { "" }
    grade_tag = if model.phase == "over" { " grade=${grade(score(model))}" } else { "" }
    "HANABI viewer=${model.viewer} ${state} score=${U64.to_str(score(model))} clues=${U64.to_str(model.clues)} fuses=${U64.to_str(model.fuses)} deck=${U64.to_str(List.len(model.deck))}${cpu_tag}${grade_tag}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    discards = if List.is_empty(model.discards) { "none" } else { Str.join_with(List.map(model.discards, card_text), " ") }
    grade_text = if model.phase == "over" { " grade=${grade(score(model))}" } else { "" }
    score_line = "Score ${U64.to_str(score(model))}/25 clues=${U64.to_str(model.clues)} fuses=${U64.to_str(model.fuses)}/3 deck=${U64.to_str(List.len(model.deck))}${grade_text}"
    root = Ui.document([
        Ui.page("Hanabi", [
            Ui.heading(1, "Hanabi as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Hands", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Table", [Ui.list("unordered", [Ui.item_text(score_line), Ui.item_text("Fireworks: ${fireworks_line(model)}"), Ui.item_text("Discards: ${discards}"), Ui.item_text(goal_line(model)), Ui.item_text(warning_line(model)), Ui.item_text(buttons_line)])]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("hanabi", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Hanabi", root, [
        Ui.action("hint", "hint p2 red", "Hint"),
        Ui.action("play", "play 1", "Play slot 1"),
        Ui.action("discard", "discard 1", "Discard slot 1"),
        Ui.action("solo", "solo", "Solo (CPU partners)"),
        Ui.action("suggest", "suggest", "Suggest a move"),
        Ui.action("auto", "auto", "Auto move"),
        Ui.action("rematch", "rematch", "Rematch (seed + 1)"),
        Ui.action("next", "next", "Next game"),
        Ui.action("reset", "reset", "New game"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    n = List.len(model.journal)
    recent = List.map(List.drop_first(model.journal, if n > 4 { n - 4 } else { 0 }), |e| "  | ${e}")
    table = "  fireworks ${fireworks_line(model)} score=${U64.to_str(score(model))}/25 clues=${U64.to_str(model.clues)} fuses=${U64.to_str(model.fuses)}/3 deck=${U64.to_str(List.len(model.deck))}"
    banner = if model.phase == "over" { ["  *** GAME OVER score=${U64.to_str(score(model))}/25 grade=${grade(score(model))} - [Next] next game [Rematch] seed+1 ***"] } else { [] }
    extra = List.concat(banner, ["  ${goal_line(model)}", "  ${warning_line(model)}", "  ${buttons_line}"])
    Line.format_lines(List.append(List.concat(List.concat(List.concat(List.prepend(body, status_line(model)), [table]), extra), recent), model.last_msg))
}

# --- Records, snapshot, restore --------------------------------------------

## Records carry the shared table and the journal. Hands never reach them:
## a seat that reads the records must not learn its own cards.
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("hanabi") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "score", value: RocJson.Number(U64.to_str(score(model))) },
    { key: "grade", value: RocJson.String(if model.phase == "over" { grade(score(model)) } else { "in_progress" }) },
    { key: "max_score", value: RocJson.Number(U64.to_str(max_score(model))) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "fireworks", value: RocJson.String(fireworks_line(model)) },
    { key: "clues", value: RocJson.Number(U64.to_str(model.clues)) },
    { key: "fuses", value: RocJson.Number(U64.to_str(model.fuses)) },
    { key: "deck_left", value: RocJson.Number(U64.to_str(List.len(model.deck))) },
    { key: "discards", value: RocJson.Array(List.map(model.discards, |c| RocJson.String(card_text(c)))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hanabi") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array(List.map(RocList.indices(List.len(model.hands)), |i| RocJson.String(seat_name(i)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { U64.to_str(score(model)) } else { "in_progress" }) },
        ]),
    },
]), "{}")

nums_json : List(U64) -> RocJson
nums_json = |list| RocJson.Array(List.map(list, |n| RocJson.Number(U64.to_str(n))))

## The `cpu` field is additive: snapshots from before solo play have no
## `cpu` field and restore with CPU partners off (see `restore`).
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
    { key: "v", value: RocJson.String("HANABI1") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.Number(U64.to_str(model.turn)) },
    { key: "clues", value: RocJson.Number(U64.to_str(model.clues)) },
    { key: "fuses", value: RocJson.Number(U64.to_str(model.fuses)) },
    { key: "last_round", value: RocJson.Bool(model.last_round) },
    { key: "turns_left", value: RocJson.Number(U64.to_str(model.turns_left)) },
    { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "deck", value: nums_json(model.deck) },
    { key: "stacks", value: nums_json(model.stacks) },
    { key: "discards", value: nums_json(model.discards) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    {
        key: "hands",
        value: RocJson.Array(List.map(model.hands, |hand| RocJson.Array(List.map(hand, |c| RocJson.Object([
            { key: "card", value: RocJson.Number(U64.to_str(c.card)) },
            { key: "c", value: RocJson.Bool(c.color_known) },
            { key: "n", value: RocJson.Bool(c.number_known) },
        ]))))),
    },
]), "{}")

json_nums : RocJson, Str -> List(U64)
json_nums = |obj, key| List.map(json_array_or(obj, key), |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 19, 999)
    Err(_) => 999
})

## A snapshot is taken back only if its table is one play could reach: 2 to
## 5 hands no larger than the hand size, every card of the deck exactly once
## across the deck, the hands, the discards and the fireworks, and tokens in
## range. The `cpu` flag is optional, so a HANABI1 snapshot from before
## solo play restores with CPU partners off.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "HANABI1" {
            init(0)
        } else {
            seed = RocJson.get_digits_u64_or(obj, "seed", 19, 0)
            hands = List.map(json_array_or(obj, "hands"), |h| match RocJson.as_array(h) {
                Ok(items) => List.map(items, |item| { card: RocJson.get_digits_u64_or(item, "card", 19, 999), color_known: RocJson.get_bool_or(item, "c", Bool.False), number_known: RocJson.get_bool_or(item, "n", Bool.False) })
                Err(_) => []
            })
            n = List.len(hands)
            deck = json_nums(obj, "deck")
            stacks = json_nums(obj, "stacks")
            discards = json_nums(obj, "discards")
            held = List.fold(hands, [], |acc, h| List.concat(acc, List.map(h, |c| c.card)))
            loose = List.concat(List.concat(deck, discards), held)
            cards_ok = List.all(loose, |c| c < deck_size) and List.all(RocList.indices(List.len(loose)), |i| List.count_if(loose, |c| c == (List.get(loose, i) ?? 999)) == 1)
            counted = List.len(loose) + List.fold(stacks, 0, |acc, x| acc + x) == deck_size
            phase = RocJson.get_string_or(obj, "phase", "play")
            turn = RocJson.get_digits_u64_or(obj, "turn", 19, 0)
            clues = RocJson.get_digits_u64_or(obj, "clues", 19, 99)
            fuses = RocJson.get_digits_u64_or(obj, "fuses", 19, 99)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            viewer_ok = viewer == "spectator" or (match seat_index(viewer) {
                Ok(i) => i < n
                Err(_) => Bool.False
            })
            shape_ok = n >= 2 and n <= 5 and List.all(hands, |h| List.len(h) <= hand_size(n)) and List.len(stacks) == 5 and List.all(stacks, |s| s <= 5)
            if !shape_ok or !cards_ok or !counted or turn >= n or clues > max_clues or fuses > max_fuses or !(phase == "play" or phase == "over") {
                init(seed)
            } else {
                {
                    difficulty: "normal",
                    hands: hands,
                    deck: deck,
                    stacks: stacks,
                    discards: discards,
                    clues: clues,
                    fuses: fuses,
                    turn: turn,
                    last_round: RocJson.get_bool_or(obj, "last_round", Bool.False),
                    turns_left: RocJson.get_digits_u64_or(obj, "turns_left", 19, 0),
                    phase: phase,
                    viewer: if viewer_ok { viewer } else { "p1" },
                    seed: seed,
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    cpu: RocJson.get_bool_or(obj, "cpu", Bool.False),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY hanabi")),
                }
            }
        }
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

# --- Small helpers ---------------------------------------------------------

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

start : Model
start = init(0)

line_at : List(Str), U64 -> Str
line_at = |lines, idx| List.get(lines, idx) ?? ""

card_in : Model, U64, U64 -> U64
card_in = |model, seat, slot| (List.get(hand_at(model, seat), slot) ?? { card: 0, color_known: Bool.False, number_known: Bool.False }).card

## The slot (from 1) of the first card in a seat's hand that passes `keep`.
slot_where : Model, U64, (U64 -> Bool) -> Try(U64, [NotFound])
slot_where = |model, seat, keep| {
    found = List.find_first(List.map_with_index(hand_at(model, seat), |c, i| { card: c.card, slot: i + 1 }), |e| keep(e.card))
    match found {
        Ok(e) => Ok(e.slot)
        Err(_) => Err(NotFound)
    }
}

## A careful table that only discards, hinting whenever the clue tokens are
## full, until the deck runs out and the last round ends.
drain : Model, U64 -> Model
drain = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else {
        me = seat_name(model.turn)
        other = seat_name((model.turn + 1) % List.len(model.hands))
        n = card_number(card_in(model, (model.turn + 1) % List.len(model.hands), 0))
        action = if model.clues >= max_clues { "hint ${other} ${U64.to_str(n)}" } else { "discard 1" }
        drain(run(model, ["as ${me}", action]), fuel - 1)
    }
}

## A reckless table that plays its first card every turn.
reckless : Model, U64 -> Model
reckless = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else {
        reckless(run(model, ["as ${seat_name(model.turn)}", "play 1"]), fuel - 1)
    }
}

## A solo table: p1 only discards, hinting when the clue tokens are full;
## the CPU partner answers inside each update.
solo_drain : Model, U64 -> Model
solo_drain = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else {
        n = card_number(card_in(model, 1, 0))
        action = if model.clues >= max_clues { "hint p2 ${U64.to_str(n)}" } else { "discard 1" }
        solo_drain(run(model, [action]), fuel - 1)
    }
}

# The deck holds each of the fifty cards once, in an order set by the seed.
expect {
    d = shuffled(0)
    List.len(d) == 50
    and List.all(RocList.indices(50), |c| List.count_if(d, |x| x == c) == 1)
    and shuffled(1) != d
    and List.count_if(d, |c| card_number(c) == 1) == 15
    and List.count_if(d, |c| card_number(c) == 5) == 5
    and List.count_if(d, |c| card_colour(c) == 4) == 10
}
expect card_text(0) == "R1" and card_text(9) == "R5" and card_text(45) == "W3" and card_text(49) == "W5"

# Two seats hold five cards each; four or five seats hold four.
expect start.clues == 8 and List.len(start.deck) == 40 and List.all(start.hands, |h| List.len(h) == 5) and start.turn == 0
expect {
    m = run(start, ["seats 4"])
    List.len(m.hands) == 4 and List.all(m.hands, |h| List.len(h) == 4) and List.len(m.deck) == 34 and m.last_msg == "SEATS 4"
}
expect run(start, ["seats 6"]).last_msg == "ERROR: seats_must_be_2_to_5"
expect run(start, ["discard 1"]).last_msg == "ERROR: clue_tokens_full"
# A refused move starts nothing, so the seats can still change.
expect run(start, ["discard 1", "seats 3"]).last_msg == "SEATS 3"
expect run(start, ["hint p2 ${U64.to_str(card_number(card_in(start, 1, 0)))}", "seats 3"]).last_msg == "ERROR: seats_fixed_once_play_starts"
expect run(start, ["as p3"]).last_msg == "ERROR: invalid_viewer"

# Each seat sees every hand but its own; a spectator sees them all.
expect {
    mine = projection(start, "p1")
    theirs = projection(start, "p2")
    line_at(mine, 0) == "p1 (you): ?? ?? ?? ?? ??"
    and Str.starts_with(line_at(mine, 1), "p2: ${card_text(card_in(start, 1, 0))} ")
    and line_at(theirs, 1) == "p2 (you): ?? ?? ?? ?? ??"
    and Str.starts_with(line_at(theirs, 0), "p1: ${card_text(card_in(start, 0, 0))} ")
    and !(Str.contains(line_at(projection(start, "spectator"), 0), "?"))
}

# The inverse projection exposes a known colour but not its unknown
# number. Distinct private card values with identical hint marks produce
# the same own-seat view; a different seated viewer intentionally sees
# the difference. An invalid viewer never acquires spectator visibility.
expect {
    original = hand_at(start, 0)
    a = put_hand(start, 0, List.prepend(List.drop_first(original, 1), { card: 0, color_known: Bool.True, number_known: Bool.False }))
    b = put_hand(start, 0, List.prepend(List.drop_first(original, 1), { card: 3, color_known: Bool.True, number_known: Bool.False }))
    projection(a, "p1") == projection(b, "p1")
    and Str.starts_with(line_at(projection(a, "p1"), 0), "p1 (you): R? ")
    and projection(a, "p2") != projection(b, "p2")
    and projection(a, "spectator") != projection(b, "spectator")
    and projection(a, "p5") == ["p1: ?? ?? ?? ?? ??", "p2: ?? ?? ?? ?? ??"]
    and projection(b, "invalid") == projection(a, "p5")
    and records(a) == records(b)
}

# A hint costs a clue, marks every matching card, and passes the turn.
expect {
    first = card_in(start, 1, 0)
    colour = List.get(colour_names, card_colour(first)) ?? ""
    m = run(start, ["hint p2 ${colour}"])
    hinted = List.get(hand_at(m, 1), 0) ?? { card: 0, color_known: Bool.False, number_known: Bool.False }
    m.clues == 7
    and m.turn == 1
    and hinted.color_known
    and !hinted.number_known
    and List.all(hand_at(m, 1), |c| c.color_known == (card_colour(c.card) == card_colour(first)))
    and Str.starts_with(line_at(projection(m, "p2"), 1), "p2 (you): ${List.get(colour_letters, card_colour(first)) ?? ""}? ")
    and Str.starts_with(m.last_msg, "HINT p2 ${colour} slots=1")
    and List.any(m.journal, |e| Str.starts_with(e, "p1 hints p2 ${colour}: slots 1"))
}
expect {
    missing = List.find_first([1, 2, 3, 4, 5], |n| !(List.any(hand_at(start, 1), |c| card_number(c.card) == n)))
    match missing {
        Ok(n) => run(start, ["hint p2 ${U64.to_str(n)}"]).last_msg == "ERROR: hint_touches_no_card"
        Err(_) => Bool.True
    }
}
expect run(start, ["hint p1 red"]).last_msg == "ERROR: cannot_hint_yourself"
expect run(start, ["hint p2 purple"]).last_msg == "ERROR: hint_must_be_a_colour_or_1_to_5"
expect run(start, ["hint p9 red"]).last_msg == "ERROR: invalid_seat"
expect run(start, ["as p2", "hint p1 red"]).last_msg == "ERROR: not_your_turn p1 to act"
expect run(start, ["as spectator", "play 1"]).last_msg == "ERROR: not_your_turn p1 to act"
expect parse_hint("r") == Ok({ is_colour: Bool.True, value: 0, label: "red" }) and parse_hint("4") == Ok({ is_colour: Bool.False, value: 4, label: "4s" })

# Discarding needs a spent clue, returns it, and draws a replacement.
expect {
    m = run(start, ["hint p2 ${U64.to_str(card_number(card_in(start, 1, 0)))}", "as p2", "discard 1"])
    m.clues == 8
    and m.discards == [card_in(start, 1, 0)]
    and List.len(hand_at(m, 1)) == 5
    and List.len(m.deck) == 39
    and card_in(m, 1, 4) == (List.first(start.deck) ?? 99)
    and m.turn == 0
}
expect run(start, ["play 9"]).last_msg == "ERROR: slot_must_be_1_to_5"

# A card that continues its firework scores; one that does not burns a fuse.
expect {
    match slot_where(start, 0, |c| card_number(c) == 1) {
        Ok(slot) => {
            m = run(start, ["play ${U64.to_str(slot)}"])
            score(m) == 1 and m.fuses == 0 and Str.starts_with(m.last_msg, "PLAYED ") and List.len(hand_at(m, 0)) == 5
        }
        Err(_) => Bool.True
    }
}
expect {
    match slot_where(start, 0, |c| card_number(c) > 1) {
        Ok(slot) => {
            m = run(start, ["play ${U64.to_str(slot)}"])
            score(m) == 0 and m.fuses == 1 and List.len(m.discards) == 1 and Str.starts_with(m.last_msg, "MISPLAYED ")
        }
        Err(_) => Bool.True
    }
}

# Playing blind ends the game, by fuses or by the deck.
expect {
    m = reckless(start, 200)
    m.phase == "over" and (m.fuses == 3 or List.is_empty(m.deck)) and run(m, ["play 1"]).last_msg == "ERROR: game_over"
}

# Once the deck runs out every seat gets one more turn.
expect {
    m = drain(start, 400)
    empty_at = List.find_first(List.map_with_index(m.journal, |e, i| { e: e, i: i }), |x| x.e == "the deck is empty: one more turn each")
    after = match empty_at {
        Ok(x) => List.len(m.journal) - x.i - 1
        Err(_) => 0
    }
    m.phase == "over"
    and List.is_empty(m.deck)
    and score(m) == 0
    and m.fuses == 0
    and after == 4
    and List.any(m.journal, |e| e == "game over, the last round ended: score 0")
    and List.len(m.discards) + List.fold(m.hands, 0, |acc, h| acc + List.len(h)) == 50
}

# Records carry the table, never a hand.
expect {
    rec = records(start)
    List.all(hand_at(start, 0), |c| !(Str.contains(rec, card_text(c.card)))) and Str.contains(rec, "R0 Y0 G0 B0 W0")
}

# A snapshot restores the same game; broken ones restore a fresh game.
expect {
    m = drain(start, 30)
    back = restore(snapshot(m))
    back == m and stdio_view(back) == stdio_view(m)
}
expect restore("not json") == init(0)
expect {
    dup = { ..start, deck: List.append(List.drop_first(start.deck, 1), card_in(start, 0, 0)) }
    restore(snapshot(dup)) == init(0)
}
expect restore(snapshot({ ..start, clues: 9 })) == init(0)

# Text from a snapshot never carries terminal escapes into views.
expect {
    raw = snapshot({ ..start, last_msg: "hi \u(001b)[31mthere", journal: ["x \u(001b)[2J"] })
    !(Line.has_escape(stdio_view(restore(raw))))
}

# Reset keeps the seat count and the viewer.
expect {
    three = run(start, ["seats 3"])
    m = run(three, ["hint p2 ${U64.to_str(card_number(card_in(three, 1, 0)))}", "as p2", "reset"])
    List.len(m.hands) == 3 and m.viewer == "p2" and m.clues == 8 and m.last_msg == "RESET hanabi"
}

# Solo: CPU seats answer inside the update and hand the turn back to p1.
expect {
    m = run(start, ["solo", "hint p2 ${U64.to_str(card_number(card_in(start, 1, 0)))}"])
    m.cpu and m.viewer == "p1" and m.turn == 0 and m.phase == "play" and List.len(m.journal) == 2
}
expect {
    four = run(start, ["seats 4", "solo"])
    m = run(four, ["hint p2 ${U64.to_str(card_number(card_in(four, 1, 0)))}"])
    m.turn == 0 and List.len(m.journal) == 4
}
expect run(start, ["solo", "cpu off"]).cpu == Bool.False and run(start, ["cpu maybe"]).last_msg == "ERROR: cpu_must_be_on_or_off"

# A solo game runs to the end on p1 discards alone; the CPU never misplays.
expect {
    m = solo_drain(run(start, ["solo"]), 200)
    m.phase == "over" and m.fuses == 0 and Str.contains(m.last_msg, "grade=")
}

# The CPU plays only what its hint marks prove playable.
expect {
    # R1 sits unknown in p2's hand: playable in fact, but not knowable.
    blind = { ..start, cpu: Bool.True, turn: 1, clues: 0, hands: [hand_at(start, 0), [{ card: 0, color_known: Bool.False, number_known: Bool.False }, { card: 13, color_known: Bool.False, number_known: Bool.False }]] }
    cpu_choose(blind, 1).kind == "discard"
}
expect {
    known = { ..start, cpu: Bool.True, turn: 1, clues: 0, hands: [hand_at(start, 0), [{ card: 0, color_known: Bool.True, number_known: Bool.True }, { card: 13, color_known: Bool.False, number_known: Bool.False }]] }
    choice = cpu_choose(known, 1)
    choice.kind == "play" and choice.slot == 1
}
expect {
    # A known 2 with only the red stack wanting a 2 is not a known play,
    # but a known 2 when every stack wants a 2 is.
    unsure = { ..start, cpu: Bool.True, turn: 1, clues: 0, stacks: [1, 0, 0, 0, 0], hands: [hand_at(start, 0), [{ card: 3, color_known: Bool.False, number_known: Bool.True }, { card: 13, color_known: Bool.False, number_known: Bool.False }]] }
    sure = { ..unsure, stacks: [1, 1, 1, 1, 1] }
    cpu_choose(unsure, 1).kind != "play" and cpu_choose(sure, 1).kind == "play" and cpu_choose(sure, 1).slot == 1
}

# Next starts seed + 1 with the same seats and CPU setting, only once over.
expect run(start, ["next"]).last_msg == "ERROR: game_not_over"
expect {
    over = { ..reckless(start, 200), cpu: Bool.True }
    m = run(over, ["next"])
    m.phase == "play" and m.seed == over.seed + 1 and m.cpu and m.viewer == "p1" and List.len(m.hands) == List.len(over.hands) and m.clues == 8 and List.is_empty(m.journal)
}

# Grades follow the standard bands and show in the view and the records.
expect grade(25) == "legendary" and grade(20) == "great" and grade(15) == "good" and grade(10) == "okay" and grade(5) == "poor" and grade(0) == "horrible"
expect {
    over = reckless(start, 200)
    Str.contains(status_line(over), "grade=${grade(score(over))}") and Str.contains(records(over), grade(score(over)))
}

# A HANABI1 snapshot from before solo play (no cpu field) still restores,
# and a solo snapshot round-trips with the flag set.
expect {
    m = restore("{\"v\":\"HANABI1\",\"viewer\":\"p1\",\"phase\":\"play\",\"turn\":0,\"clues\":8,\"fuses\":0,\"last_round\":false,\"turns_left\":0,\"seed\":7,\"steps\":0,\"last_msg\":\"READY hanabi\",\"deck\":[10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49],\"stacks\":[0,0,0,0,0],\"discards\":[],\"journal\":[],\"hands\":[[{\"card\":0,\"c\":false,\"n\":false},{\"card\":1,\"c\":false,\"n\":false},{\"card\":2,\"c\":false,\"n\":false},{\"card\":3,\"c\":false,\"n\":false},{\"card\":4,\"c\":false,\"n\":false}],[{\"card\":5,\"c\":false,\"n\":false},{\"card\":6,\"c\":false,\"n\":false},{\"card\":7,\"c\":false,\"n\":false},{\"card\":8,\"c\":false,\"n\":false},{\"card\":9,\"c\":false,\"n\":false}]]}")
    !m.cpu and m.seed == 7 and m.turn == 0 and List.len(m.deck) == 40 and card_in(m, 0, 0) == 0 and card_in(m, 1, 4) == 9
}
expect {
    m = run(start, ["solo"])
    restore(snapshot(m)) == m
}

# Suggest names a move without making it; Auto makes it and, in solo,
# the CPU partner answers inside the same update.
expect {
    suggested = run(start, ["solo", "suggest"])
    m = run(suggested, ["auto"])
    Str.contains(suggested.last_msg, "SUGGEST ")
    and List.is_empty(suggested.journal) and suggested.turn == 0
    and List.len(m.journal) == 2 and m.turn == 0 and m.phase == "play"
}
expect {
    m = run(start, ["auto"])
    List.len(m.journal) == 1 and m.turn == 1
}

# Critical discards cap the best reachable score, and the view warns.
expect {
    no_red_five = { ..start, discards: [9] }
    no_red_ones = { ..start, discards: [0, 1, 2] }
    max_score(start) == 25 and max_score(no_red_five) == 24 and max_score(no_red_ones) == 20
    and Str.contains(stdio_view(no_red_five), "max score now 24/25")
    and Str.contains(stdio_view(start), "[Auto]")
    and Str.contains(stdio_view(start), "goal: build all five fireworks")
    and Str.contains(stdio_view({ ..start, fuses: 2 }), "one fuse left")
    and Str.contains(stdio_view({ ..start, phase: "over" }), "GAME OVER")
}

# The CPU hints to save a critical card: p1 holds an unknown red 5 and
# nothing playable, so the save hint names the 5s.
expect {
    unknown = { card: 13, color_known: Bool.False, number_known: Bool.False }
    m = { ..start, cpu: Bool.True, turn: 1, clues: 8, hands: [[{ card: 9, color_known: Bool.False, number_known: Bool.False }, unknown], [unknown, unknown]] }
    choice = cpu_choose(m, 1)
    choice.kind == "hint" and choice.target == 0 and choice.value == "5"
    and critical_actual(m, 9) and !critical_actual(m, 13)
}

# Rematch starts seed + 1 keeping seats and CPU at any time; slot
# aliases are the same move as the spaced commands.
expect {
    m = run(start, ["seats 3", "solo", "rematch"])
    m.seed == 1 and List.len(m.hands) == 3 and m.cpu and m.turn == 0 and m.clues == 8
    and run(start, ["play1"]) == run(start, ["play 1"])
    and run(start, ["discard1"]).last_msg == run(start, ["discard 1"]).last_msg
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
