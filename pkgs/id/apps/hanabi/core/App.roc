import lib.Ui
import lib.Line
import lib.RocJson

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
## - Every view is a projection for one viewer (`as p1`, `as spectator`). A
##   seat sees every hand except its own; its own cards show only what hints
##   told it. Records carry the fireworks, discards, tokens and journal, never
##   a hand.

HandCard : { card : U64, color_known : Bool, number_known : Bool }

Model : {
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
shuffled = |seed| shuffle_from(seq(deck_size), [], xorshift(seed + 1))

shuffle_from : List(U64), List(U64), U64 -> List(U64)
shuffle_from = |left, acc, rng| {
    n = List.len(left)
    if n == 0 {
        acc
    } else {
        idx = rng % n
        card = List.get(left, idx) ?? 0
        rest = List.concat(List.take_first(left, idx), List.drop_first(left, idx + 1))
        shuffle_from(rest, List.append(acc, card), xorshift(rng))
    }
}

new_game : U64, U64 -> Model
new_game = |seed, n| {
    deck = shuffled(seed)
    size = hand_size(n)
    hands = List.map(seq(n), |i| List.map(List.sublist(deck, { start: i * size, len: size }), |c| { card: c, color_known: Bool.False, number_known: Bool.False }))
    {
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
        last_msg: "READY hanabi seats=${U64.to_str(n)} viewer=p1 turn=p1",
    }
}

init : U64 -> Model
init = |seed| new_game(seed, 2)

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "COMMANDS: as p1..p5|spectator | seats <2-5> | hint <seat> <red|yellow|green|blue|white|1-5> | play <slot> | discard <slot> | reset | quit"

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "seats" => handle_seats(model, arg(cmd.args, 0))
        "hint" => handle_hint(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "clue" => handle_hint(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "play" => handle_play(model, arg(cmd.args, 0))
        "discard" => handle_discard(model, arg(cmd.args, 0))
        "reset" => {
            fresh = new_game(model.seed, List.len(model.hands))
            { ..fresh, viewer: model.viewer, last_msg: "RESET hanabi" }
        }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE hanabi" }
        _ => fail(model, "unknown_command ${cmd.command}")
    }
    if cmd.command == "" {
        next
    } else {
        { ..next, steps: next.steps + 1 }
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
    n = parse_u64_or(text, 0)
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
        { ..fresh, viewer: if keep { model.viewer } else { "p1" }, steps: model.steps, last_msg: "SEATS ${U64.to_str(n)}" }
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
            n = parse_u64_or(text, 0)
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
    slot = parse_u64_or(slot_text, 0)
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
        last_msg: "${msg} OVER score=${U64.to_str(total)}",
    }
}

score : Model -> U64
score = |model| List.fold(model.stacks, 0, |acc, x| acc + x)

hand_at : Model, U64 -> List(HandCard)
hand_at = |model, idx| List.get(model.hands, idx) ?? []

put_hand : Model, U64, List(HandCard) -> Model
put_hand = |model, idx, hand| { ..model, hands: List.map_with_index(model.hands, |h, i| if i == idx { hand } else { h }) }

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
projection = |model, viewer| List.map_with_index(model.hands, |hand, i| {
    name = seat_name(i)
    cards = if name == viewer { List.map(hand, known_text) } else { List.map(hand, seen_text) }
    whose = if name == viewer { " (you)" } else { "" }
    "${name}${whose}: ${Str.join_with(cards, " ")}"
})

fireworks_line : Model -> Str
fireworks_line = |model| Str.join_with(List.map_with_index(model.stacks, |s, i| "${List.get(colour_letters, i) ?? "?"}${U64.to_str(s)}"), " ")

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "over" } else { "turn=${seat_name(model.turn)}" }
    "HANABI viewer=${model.viewer} ${state} score=${U64.to_str(score(model))} clues=${U64.to_str(model.clues)} fuses=${U64.to_str(model.fuses)} deck=${U64.to_str(List.len(model.deck))}"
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
    root = Ui.document([
        Ui.page("Hanabi", [
            Ui.heading(1, "Hanabi as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Hands", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Table", [Ui.list("unordered", [Ui.item_text("Fireworks: ${fireworks_line(model)}"), Ui.item_text("Discards: ${discards}")])]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("hanabi", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Hanabi", root, [
        Ui.action("hint", "hint p2 red", "Hint"),
        Ui.action("play", "play 1", "Play slot 1"),
        Ui.action("discard", "discard 1", "Discard slot 1"),
        Ui.action("reset", "reset", "New game"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    n = List.len(model.journal)
    recent = List.map(List.drop_first(model.journal, if n > 4 { n - 4 } else { 0 }), |e| "  | ${e}")
    table = "  fireworks ${fireworks_line(model)}"
    Line.format_lines(List.append(List.concat(List.concat(List.prepend(body, status_line(model)), [table]), recent), model.last_msg))
}

# --- Records, snapshot, restore --------------------------------------------

## Records carry the shared table and the journal. Hands never reach them:
## a seat that reads the records must not learn its own cards.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("hanabi") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "score", value: RocJson.Number(U64.to_str(score(model))) },
    { key: "fireworks", value: RocJson.String(fireworks_line(model)) },
    { key: "clues", value: RocJson.Number(U64.to_str(model.clues)) },
    { key: "fuses", value: RocJson.Number(U64.to_str(model.fuses)) },
    { key: "deck_left", value: RocJson.Number(U64.to_str(List.len(model.deck))) },
    { key: "discards", value: RocJson.Array(List.map(model.discards, |c| RocJson.String(card_text(c)))) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hanabi") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array(List.map(seq(List.len(model.hands)), |i| RocJson.String(seat_name(i)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { U64.to_str(score(model)) } else { "in_progress" }) },
        ]),
    },
]))

nums_json : List(U64) -> RocJson
nums_json = |list| RocJson.Array(List.map(list, |n| RocJson.Number(U64.to_str(n))))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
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
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "deck", value: nums_json(model.deck) },
    { key: "stacks", value: nums_json(model.stacks) },
    { key: "discards", value: nums_json(model.discards) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    {
        key: "hands",
        value: RocJson.Array(List.map(model.hands, |hand| RocJson.Array(List.map(hand, |c| RocJson.Object([
            { key: "card", value: RocJson.Number(U64.to_str(c.card)) },
            { key: "c", value: RocJson.Bool(c.color_known) },
            { key: "n", value: RocJson.Bool(c.number_known) },
        ]))))),
    },
]))

json_nums : RocJson, Str -> List(U64)
json_nums = |obj, key| List.map(json_array_or(obj, key), |v| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, 999)
    Err(_) => 999
})

## A snapshot is taken back only if its table is one play could reach: 2 to
## 5 hands no larger than the hand size, every card of the deck exactly once
## across the deck, the hands, the discards and the fireworks, and tokens in
## range.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "HANABI1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            hands = List.map(json_array_or(obj, "hands"), |h| match RocJson.as_array(h) {
                Ok(items) => List.map(items, |item| { card: json_u64_or(item, "card", 999), color_known: json_bool_or(item, "c", Bool.False), number_known: json_bool_or(item, "n", Bool.False) })
                Err(_) => []
            })
            n = List.len(hands)
            deck = json_nums(obj, "deck")
            stacks = json_nums(obj, "stacks")
            discards = json_nums(obj, "discards")
            held = List.fold(hands, [], |acc, h| List.concat(acc, List.map(h, |c| c.card)))
            loose = List.concat(List.concat(deck, discards), held)
            cards_ok = List.all(loose, |c| c < deck_size) and List.all(seq(List.len(loose)), |i| List.count_if(loose, |c| c == (List.get(loose, i) ?? 999)) == 1)
            counted = List.len(loose) + List.fold(stacks, 0, |acc, x| acc + x) == deck_size
            phase = json_str_or(obj, "phase", "play")
            turn = json_u64_or(obj, "turn", 0)
            clues = json_u64_or(obj, "clues", 99)
            fuses = json_u64_or(obj, "fuses", 99)
            viewer = json_str_or(obj, "viewer", "p1")
            viewer_ok = viewer == "spectator" or (match seat_index(viewer) {
                Ok(i) => i < n
                Err(_) => Bool.False
            })
            shape_ok = n >= 2 and n <= 5 and List.all(hands, |h| List.len(h) <= hand_size(n)) and List.len(stacks) == 5 and List.all(stacks, |s| s <= 5)
            if !shape_ok or !cards_ok or !counted or turn >= n or clues > max_clues or fuses > max_fuses or !(phase == "play" or phase == "over") {
                init(seed)
            } else {
                {
                    hands: hands,
                    deck: deck,
                    stacks: stacks,
                    discards: discards,
                    clues: clues,
                    fuses: fuses,
                    turn: turn,
                    last_round: json_bool_or(obj, "last_round", Bool.False),
                    turns_left: json_u64_or(obj, "turns_left", 0),
                    phase: phase,
                    viewer: if viewer_ok { viewer } else { "p1" },
                    seed: seed,
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY hanabi")),
                }
            }
        }
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# --- Small helpers ---------------------------------------------------------

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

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

# The deck holds each of the fifty cards once, in an order set by the seed.
expect {
    d = shuffled(0)
    List.len(d) == 50
    and List.all(seq(50), |c| List.count_if(d, |x| x == c) == 1)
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
