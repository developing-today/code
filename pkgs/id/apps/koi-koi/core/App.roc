import lib.Ui
import lib.Line
import lib.RocJson

## koi-koi: two-seat Koi-Koi on the 48-card hanafuda deck. Match a card
## from the hand, then the top of the draw pile, to a field card of the
## same month; captured cards build yaku, and a seat that makes or betters
## a yaku chooses to stop for its points or call koi-koi and play on.
##
## Pure and deterministic: each round's deck is shuffled from the match seed
## and the round number, never from a clock, so the same commands give the
## same game on every platform.
##
## - The deck has twelve months of four cards. A card is named by its month
##   and a letter from its best card down: `1a` is the January crane, `11a`
##   the rain man, `12d` a plain paulownia.
## - Each round deals eight cards to each seat and eight face up to the
##   field; the other 24 are the draw pile. A deal that puts all four cards
##   of a month on the field is shuffled again.
## - The dealer moves first. On a turn a seat plays a hand card: with one
##   field card of its month it captures both, with two it names which one,
##   with three it captures all four, and with none the card joins the
##   field. Then the top card of the pile is turned and matched the same
##   way, taking the best card when two match.
## - Yaku: five brights 10, four brights 8, four brights with the rain man
##   7, three brights without him 5; the curtain or the moon with the sake
##   cup 5 each; boar, deer and butterflies 5 and one more per extra animal;
##   three poetry ribbons 5, three blue ribbons 5, each one more per extra
##   ribbon; five animals 1, five ribbons 1 and ten plain cards 1, each one
##   more per extra card. The sake cup also counts as a plain card.
## - A seat whose turn makes or betters its yaku says `stop` to score them,
##   or `koikoi` to play on. A stop doubles at 7 points or more, and doubles
##   again when the other seat had called koi-koi. With no stop before both
##   hands are empty the round scores nothing.
## - The winner of a round deals the next; after a scoreless round the same
##   seat deals again. A match is twelve rounds unless `new` asks for fewer.
##   The higher total wins; equal totals tie.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; the field and captured cards are public, and
##   nobody sees the pile.

Model : {
    seed : U64,
    rounds_total : U64,
    round : U64,
    dealer : U64,
    hands : List(List(U64)),
    field : List(U64),
    pile : List(U64),
    captured : List(List(U64)),
    called : List(Bool),
    base : List(U64),
    phase : Str,
    turn : U64,
    scores : List(U64),
    winner : U64,
    viewer : Str,
    moves : List(Str),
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

seat_names : List(Str)
seat_names = ["p1", "p2"]

seats : U64
seats = 2

default_rounds : U64
default_rounds = 12

max_journal : U64
max_journal = 40

max_moves : U64
max_moves = 2000

## No seat: no winner yet, or a tie.
none : U64
none = 99

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, default_rounds, "p1")

new_match : U64, U64, Str -> Model
new_match = |seed, rounds_total, viewer| {
    blank = {
        seed: seed,
        rounds_total: rounds_total,
        round: 0,
        dealer: 0,
        hands: [],
        field: [],
        pile: [],
        captured: [],
        called: [],
        base: [],
        phase: "play",
        turn: 0,
        scores: [0, 0],
        winner: none,
        viewer: viewer,
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank, 0)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Cards -----------------------------------------------------------------------

## A card is `month * 4 + slot`, months 0 to 11 and slots from the best card
## of the month down.
month : U64 -> U64
month = |c| c / 4

## Kinds: 0 bright, 1 animal, 2 ribbon, 3 plain.
kinds : List(U64)
kinds = [
    0, 2, 3, 3,
    1, 2, 3, 3,
    0, 2, 3, 3,
    1, 2, 3, 3,
    1, 2, 3, 3,
    1, 2, 3, 3,
    1, 2, 3, 3,
    0, 1, 3, 3,
    1, 2, 3, 3,
    1, 2, 3, 3,
    0, 1, 2, 3,
    0, 3, 3, 3,
]

kind : U64 -> U64
kind = |c| at(kinds, c)

pictures : List(Str)
pictures = [
    "crane", "poem", "pine", "pine",
    "warbler", "poem", "plum", "plum",
    "curtain", "poem", "cherry", "cherry",
    "cuckoo", "ribbon", "wisteria", "wisteria",
    "bridge", "ribbon", "iris", "iris",
    "butterflies", "blue", "peony", "peony",
    "boar", "ribbon", "clover", "clover",
    "moon", "geese", "pampas", "pampas",
    "sake", "blue", "mum", "mum",
    "deer", "blue", "maple", "maple",
    "rainman", "swallow", "ribbon", "lightning",
    "phoenix", "paulownia", "paulownia", "paulownia",
]

crane : U64
crane = 0

curtain : U64
curtain = 8

moon : U64
moon = 28

sake : U64
sake = 32

rain_man : U64
rain_man = 40

phoenix : U64
phoenix = 44

brights : List(U64)
brights = [crane, curtain, moon, rain_man, phoenix]

poetry : List(U64)
poetry = [1, 5, 9]

blues : List(U64)
blues = [21, 33, 37]

## Boar, deer and butterflies.
ino : List(U64)
ino = [24, 36, 20]

card_name : U64 -> Str
card_name = |c| "${U64.to_str(month(c) + 1)}${bytes_to_str([List.get(Str.to_utf8("abcd"), c % 4) ?? 97])}"

## `1a` to `12d`, either case. 48 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    len = List.len(bytes)
    letter = List.last(bytes) ?? 0
    month_num = digits(bytes, 0, if len > 0 { len - 1 } else { 0 })
    if len >= 2 and len <= 3 and month_num.ok and month_num.value >= 1 and month_num.value <= 12 and letter >= 97 and letter <= 100 {
        (month_num.value - 1) * 4 + (letter - 97).to_u64()
    } else {
        48
    }
}

shown : U64 -> Str
shown = |c| "${card_name(c)}:${List.get(pictures, c) ?? "?"}"

sort_cards : List(U64) -> List(U64)
sort_cards = |list| List.keep_if(seq(48), |c| holds(list, c))

cards_text : List(U64) -> Str
cards_text = |list| if List.is_empty(list) { "(none)" } else { Str.join_with(List.map(list, shown), " ") }

shuffled : U64, U64 -> List(U64)
shuffled = |seed, salt| {
    start = { left: seq(48), out: [], rng: xorshift(seed * 2654435761 + salt * 40503 + 17) }
    done_shuffle = List.fold(seq(48), start, |acc, _| {
        next = xorshift(acc.rng)
        n = List.len(acc.left)
        pick = (next / 1024) % n
        c = List.get(acc.left, pick) ?? 0
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, c), rng: next }
    })
    done_shuffle.out
}

## A field holding all four cards of one month.
has_four : List(U64) -> Bool
has_four = |field| List.any(seq(12), |m| List.len(List.keep_if(field, |c| month(c) == m)) == 4)

# --- Yaku ------------------------------------------------------------------------

Yaku : { name : Str, points : U64 }

count_in : List(U64), List(U64) -> U64
count_in = |caps, wanted| List.len(List.keep_if(wanted, |c| holds(caps, c)))

## The yaku a pile of captured cards makes.
yaku_of : List(U64) -> List(Yaku)
yaku_of = |caps| {
    lights = count_in(caps, brights)
    rain = holds(caps, rain_man)
    animals = List.len(List.keep_if(caps, |c| kind(c) == 1))
    ribbons = List.len(List.keep_if(caps, |c| kind(c) == 2))
    plain = List.len(List.keep_if(caps, |c| kind(c) == 3 or c == sake))
    bright_yaku = if lights == 5 {
        [{ name: "five brights", points: 10 }]
    } else if lights == 4 and !rain {
        [{ name: "four brights", points: 8 }]
    } else if lights == 4 {
        [{ name: "rainy four brights", points: 7 }]
    } else if lights == 3 and !rain {
        [{ name: "three brights", points: 5 }]
    } else {
        []
    }
    cups = List.concat(
        if holds(caps, curtain) and holds(caps, sake) { [{ name: "flower viewing", points: 5 }] } else { [] },
        if holds(caps, moon) and holds(caps, sake) { [{ name: "moon viewing", points: 5 }] } else { [] },
    )
    sets = List.concat(
        List.concat(
            if count_in(caps, ino) == 3 { [{ name: "boar deer butterflies", points: 2 + animals }] } else { [] },
            if count_in(caps, poetry) == 3 { [{ name: "poetry ribbons", points: 2 + ribbons }] } else { [] },
        ),
        if count_in(caps, blues) == 3 { [{ name: "blue ribbons", points: 2 + ribbons }] } else { [] },
    )
    counts = List.concat(
        List.concat(
            if animals >= 5 { [{ name: "animals", points: animals - 4 }] } else { [] },
            if ribbons >= 5 { [{ name: "ribbons", points: ribbons - 4 }] } else { [] },
        ),
        if plain >= 10 { [{ name: "plain", points: plain - 9 }] } else { [] },
    )
    List.concat(List.concat(bright_yaku, cups), List.concat(sets, counts))
}

points_of : List(U64) -> U64
points_of = |caps| List.fold(yaku_of(caps), 0.U64, |acc, y| acc + y.points)

yaku_text : List(U64) -> Str
yaku_text = |caps| {
    found = yaku_of(caps)
    if List.is_empty(found) { "none" } else { Str.join_with(List.map(found, |y| "${y.name} ${U64.to_str(y.points)}"), ", ") }
}

# --- Deal ------------------------------------------------------------------------

## Deal the next round: eight cards to each seat, eight to the field and
## the rest to the pile, shuffling again while the field holds a whole
## month.
deal : Model, U64 -> Model
deal = |model, dealer| {
    round = model.round + 1
    order = fresh_order(model.seed, round, 0)
    other = (dealer + 1) % seats
    hand_lists = put_at(put_at([[], []], dealer, sort_cards(List.take_first(order, 8))), other, sort_cards(List.sublist(order, { start: 8, len: 8 })))
    base_model = {
        ..model,
        round: round,
        dealer: dealer,
        hands: hand_lists,
        field: sort_cards(List.sublist(order, { start: 16, len: 8 })),
        pile: List.drop_first(order, 24),
        captured: [[], []],
        called: [Bool.False, Bool.False],
        base: [0, 0],
        phase: "play",
        turn: dealer,
    }
    logged = log(base_model, "round ${U64.to_str(round)} dealt, ${seat_name(dealer)} leads")
    { ..logged, last_msg: "DEAL round ${U64.to_str(round)} TURN ${seat_name(dealer)} play" }
}

fresh_order : U64, U64, U64 -> List(U64)
fresh_order = |seed, round, tries| {
    order = shuffled(seed, round * 64 + tries)
    if tries < 40 and has_four(List.sublist(order, { start: 16, len: 8 })) { fresh_order(seed, round, tries + 1) } else { order }
}

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "play" => act(model, acting_seat(model), "play ${arg(cmd.args, 0)} ${arg(cmd.args, 1)}")
        "koikoi" => act(model, acting_seat(model), "koikoi")
        "stop" => act(model, acting_seat(model), "stop")
        "new" => handle_new(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE koi-koi" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|spectator | play <card> [<field card>] | koikoi | stop | new <seed> [rounds] | quit. Cards are a month and a letter from the best card down: 1a is the crane, 11a the rain man"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < seats or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str, Str -> Model
handle_new = |model, seed_text, rounds_text| {
    seed = parse_u64_or(seed_text, 0)
    total = if rounds_text == "" { default_rounds } else { parse_u64_or(rounds_text, 0) }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if total < 1 or total > 12 {
        { ..model, last_msg: "ERROR: invalid_rounds" }
    } else {
        fresh = new_match(seed % 1000000007, total, model.viewer)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

acting_seat : Model -> U64
acting_seat = |model| seat_index(model.viewer)

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## One move by `seat`, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, U64, Str -> Model
act = |model, seat, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    verb = arg(words, 0)
    if seat >= seats {
        fail(model, "spectators_cannot_play")
    } else if model.phase == "done" {
        fail(model, "game_over")
    } else if model.turn != seat {
        fail(model, "not_your_turn")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match verb {
            "play" => do_play(model, seat, arg(words, 1), arg(words, 2))
            "koikoi" => do_koikoi(model, seat)
            "stop" => do_stop(model, seat)
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, "${seat_name(seat)} ${Str.join_with(words, " ")}") }
        }
    }
}

# --- Turns -----------------------------------------------------------------------

## The field cards a card can capture.
matches : List(U64), U64 -> List(U64)
matches = |field, c| List.keep_if(field, |f| month(f) == month(c))

## Lay `c` on the field: capture `target` with it, all three of its month,
## or leave it on the field. Returns the new field and what was taken.
lay : List(U64), U64, U64 -> { field : List(U64), taken : List(U64) }
lay = |field, c, target| {
    found = matches(field, c)
    took = if List.len(found) == 0 { [] } else if List.len(found) == 3 { found } else { [target] }
    if List.is_empty(took) {
        { field: sort_cards(List.append(field, c)), taken: [] }
    } else {
        { field: List.keep_if(field, |f| !(holds(took, f))), taken: List.prepend(took, c) }
    }
}

lay_text : U64, List(U64) -> Str
lay_text = |c, taken| if List.is_empty(taken) { "${card_name(c)} to field" } else { "${card_name(c)} takes ${Str.join_with(List.map(List.drop_first(taken, 1), card_name), " ")}" }

do_play : Model, U64, Str, Str -> Model
do_play = |model, seat, card_text, target_text| {
    c = parse_card(card_text)
    hand = hand_of(model, seat)
    found = matches(model.field, c)
    target = if target_text == "" { List.first(found) ?? 48 } else { parse_card(target_text) }
    if model.phase != "play" {
        fail(model, "say_koikoi_or_stop")
    } else if c >= 48 {
        fail(model, "unknown_card")
    } else if !(holds(hand, c)) {
        fail(model, "not_in_hand")
    } else if List.len(found) == 2 and target_text == "" {
        fail(model, "choose_a_match")
    } else if target_text != "" and !(holds(found, target)) {
        fail(model, "not_a_match")
    } else {
        first = lay(model.field, c, target)
        drawn = List.first(model.pile) ?? 48
        second = if drawn < 48 { lay(first.field, drawn, List.first(matches(first.field, drawn)) ?? 48) } else { { field: first.field, taken: [] } }
        caps = sort_cards(List.concat(List.concat(list_at(model.captured, seat), first.taken), second.taken))
        draw_said = if drawn < 48 { ", draws ${lay_text(drawn, second.taken)}" } else { "" }
        said = "PLAY ${seat_name(seat)} ${lay_text(c, first.taken)}${draw_said}"
        taken_count = List.len(first.taken) + List.len(second.taken)
        after = log(
            {
                ..model,
                hands: put_at(model.hands, seat, List.keep_if(hand, |x| x != c)),
                field: second.field,
                pile: List.drop_first(model.pile, 1),
                captured: put_at(model.captured, seat, caps),
            },
            "${seat_name(seat)} plays and takes ${U64.to_str(taken_count)} cards",
        )
        settle(after, seat, said)
    }
}

## After a turn: a seat that made or bettered its yaku decides, or must
## stop when its hand is empty; else play passes on, or the round ends
## scoreless when both hands are empty.
settle : Model, U64, Str -> Model
settle = |model, seat, said| {
    pts = points_of(list_at(model.captured, seat))
    out = List.all(model.hands, |h| List.is_empty(h))
    if pts > at(model.base, seat) and List.is_empty(hand_of(model, seat)) {
        end_round(model, seat, "LAST ${seat_name(seat)}")
    } else if pts > at(model.base, seat) {
        { ..model, phase: "decide", last_msg: "${said} YAKU ${yaku_text(list_at(model.captured, seat))} TURN ${seat_name(seat)} koikoi or stop" }
    } else if out {
        end_round(model, none, "LAST ${seat_name(seat)}")
    } else {
        nxt = (seat + 1) % seats
        { ..model, turn: nxt, last_msg: "${said} TURN ${seat_name(nxt)}" }
    }
}

do_koikoi : Model, U64 -> Model
do_koikoi = |model, seat| {
    if model.phase != "decide" {
        fail(model, "nothing_to_decide")
    } else {
        pts = points_of(list_at(model.captured, seat))
        nxt = (seat + 1) % seats
        called = log({ ..model, called: put_at(model.called, seat, Bool.True), base: put_at(model.base, seat, pts), phase: "play", turn: nxt }, "${seat_name(seat)} calls koi-koi at ${U64.to_str(pts)}")
        { ..called, last_msg: "KOIKOI ${seat_name(seat)} ${U64.to_str(pts)} TURN ${seat_name(nxt)}" }
    }
}

do_stop : Model, U64 -> Model
do_stop = |model, seat| {
    if model.phase != "decide" {
        fail(model, "nothing_to_decide")
    } else {
        end_round(model, seat, "STOP ${seat_name(seat)}")
    }
}

## What a stop is worth: the yaku, doubled at 7 or more, and doubled again
## when the other seat had called koi-koi.
stop_value : Model, U64 -> U64
stop_value = |model, seat| {
    pts = points_of(list_at(model.captured, seat))
    high = if pts >= 7 { pts * 2 } else { pts }
    if bool_at(model.called, (seat + 1) % seats) { high * 2 } else { high }
}

## Score the round for `seat` (none for a scoreless round), then deal the
## next or end the match.
end_round : Model, U64, Str -> Model
end_round = |model, seat, said| {
    gained = if seat < seats { stop_value(model, seat) } else { 0 }
    scores = if seat < seats { put_at(model.scores, seat, at(model.scores, seat) + gained) } else { model.scores }
    line = if seat < seats { "${seat_name(seat)} scores ${U64.to_str(gained)}" } else { "no score" }
    scored = log({ ..model, scores: scores }, "round ${U64.to_str(model.round)}: ${line}; ${scores_text(scores)}")
    next_dealer = if seat < seats { seat } else { model.dealer }
    if model.round >= model.rounds_total {
        top = at(scores, 0)
        winner = if top > at(scores, 1) { 0 } else if at(scores, 1) > top { 1 } else { none }
        result = if winner < none { "${seat_name(winner)} wins" } else { "tie" }
        finished = log({ ..scored, phase: "done", winner: winner }, "game over: ${result}")
        { ..finished, last_msg: "${said} ROUND ${line} GAME ${result} ${scores_text(scores)}" }
    } else {
        dealt = deal(scored, next_dealer)
        { ..dealt, last_msg: "${said} ROUND ${line} ${scores_text(scores)} ${dealt.last_msg}" }
    }
}

scores_text : List(U64) -> Str
scores_text = |scores| Str.join_with(List.map(seq(seats), |s| "${seat_name(s)}=${U64.to_str(at(scores, s))}"), " ")

# --- Projection ----------------------------------------------------------------

## The lines one viewer may see: only that seat's hand; the field and the
## captured cards are public.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    held = Str.join_with(List.map(seq(seats), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    calls = List.keep_if(seq(seats), |s| bool_at(model.called, s))
    called_text = if List.is_empty(calls) { "none" } else { Str.join_with(List.map(calls, seat_name), " ") }
    public = List.concat(
        [
            "scores: ${scores_text(model.scores)} (round ${U64.to_str(model.round)} of ${U64.to_str(model.rounds_total)}, ${seat_name(model.dealer)} dealt)",
            "field: ${cards_text(model.field)}",
            "pile: ${U64.to_str(List.len(model.pile))} cards; hands: ${held}; koi-koi called: ${called_text}",
        ],
        List.map(seq(seats), |s| "${seat_name(s)} took: ${cards_text(list_at(model.captured, s))} | yaku: ${yaku_text(list_at(model.captured, s))}"),
    )
    if idx >= seats {
        public
    } else {
        prompt = if model.phase == "done" {
            []
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.phase == "decide" {
            ["your turn: koikoi to play on, or stop for ${U64.to_str(stop_value(model, idx))}"]
        } else {
            ["your turn: play a card from your hand"]
        }
        List.concat(List.concat(["your hand: ${cards_text(hand_of(model, idx))}"], prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase != "done" { "turn=${seat_name(model.turn)}" } else if model.winner < none { "winner=${seat_name(model.winner)}" } else { "winner=tie" }
    "KOIKOI viewer=${model.viewer} round=${U64.to_str(model.round)} phase=${model.phase} ${state} ${scores_text(model.scores)}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Koi-Koi", [
            Ui.heading(1, "Koi-Koi as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("koi-koi", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Koi-Koi", root, [
        Ui.action("koikoi", "koikoi", "Koi-koi"),
        Ui.action("stop", "stop", "Stop"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: the field, the captured cards, counts,
## yaku, scores and the journal. No card in a hand or the pile appears.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("koi-koi") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "round", value: num(model.round) },
    { key: "dealer", value: RocJson.String(seat_name(model.dealer)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "field", value: RocJson.Array(List.map(model.field, |c| RocJson.String(card_name(c)))) },
    { key: "captured", value: RocJson.Array(List.map(seq(seats), |s| RocJson.Array(List.map(list_at(model.captured, s), |c| RocJson.String(card_name(c)))))) },
    { key: "yaku", value: RocJson.Array(List.map(seq(seats), |s| RocJson.String(yaku_text(list_at(model.captured, s))))) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "pile", value: num(List.len(model.pile)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("koi-koi") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seat_names, |s| RocJson.String(s))) },
            { key: "outcome", value: RocJson.String(outcome_text(model)) },
        ]),
    },
]))

outcome_text : Model -> Str
outcome_text = |model| if model.phase != "done" { "in_progress" } else if model.winner < none { seat_name(model.winner) } else { "tie" }

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed, the match length and the accepted moves; restore
## replays them, so every round is the one the seed dealt and no snapshot
## can move a card. A move list that does not replay is refused.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("KOIKOI-1") },
    { key: "seed", value: num(model.seed) },
    { key: "rounds", value: num(model.rounds_total) },
    { key: "moves", value: RocJson.Array(List.map(model.moves, |m| RocJson.String(m))) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

replay : Model, Str -> Model
replay = |model, line| {
    if Str.starts_with(model.last_msg, "ERROR") {
        model
    } else {
        words = Str.split_on(line, " ")
        act(model, seat_index(arg(words, 0)), Str.join_with(List.drop_first(words, 1), " "))
    }
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "KOIKOI-1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            total = json_u64_or(obj, "rounds", 0)
            viewer = json_str_or(obj, "viewer", "p1")
            moves = List.map(json_array(obj, "moves"), json_as_str)
            steps = json_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or total < 1 or total > 12 or List.len(moves) > max_moves or !(seat_index(viewer) < seats or viewer == "spectator") {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, total, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: json_str_or(obj, "last_msg", "") }
                }
            }
        }
}

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

bool_at : List(Bool), U64 -> Bool
bool_at = |list, idx| List.get(list, idx) ?? Bool.False

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(seq(seats), seats, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| List.get(model.hands, seat) ?? []

## The list with the item at `idx` replaced.
put_at : List(a), U64, a -> List(a)
put_at = |list, idx, value| List.map_with_index(list, |x, i| if i == idx { value } else { x })

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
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
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => json_as_str_or(v, fallback)
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| json_as_str_or(v, "")

json_as_str_or : RocJson, Str -> Str
json_as_str_or = |v, fallback| match RocJson.as_string(v) {
    Ok(s) => s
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

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

cards : Str -> List(U64)
cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 48)
}

points : Str -> U64
points = |text| points_of(cards(text))

## A round at a chosen moment, `p1` to play: hands, field and pile.
at_turn : List(Str), Str, Str -> Model
at_turn = |hand_texts, field_text, pile_text| {
    m = init(7)
    {
        ..m,
        phase: "play",
        turn: 0,
        dealer: 0,
        hands: List.map(hand_texts, |h| sort_cards(cards(h))),
        field: sort_cards(cards(field_text)),
        pile: cards(pile_text),
        captured: [[], []],
        called: [Bool.False, Bool.False],
        base: [0, 0],
    }
}

## One move by the seat on turn: play the first card, taking the best
## match; call koi-koi while four or more cards are left, else stop.
bot_step : Model -> Model
bot_step = |m| {
    s = m.turn
    who = seat_name(s)
    hand = hand_of(m, s)
    if m.phase == "done" {
        m
    } else if m.phase == "decide" {
        if List.len(hand) >= 4 { run(m, ["as ${who}", "koikoi"]) } else { run(m, ["as ${who}", "stop"]) }
    } else {
        c = List.first(hand) ?? 0
        found = matches(m.field, c)
        target = if List.len(found) == 2 { " ${card_name(List.first(found) ?? 0)}" } else { "" }
        run(m, ["as ${who}", "play ${card_name(c)}${target}"])
    }
}

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(seq(count), model, |m, _| bot_step(m))

## The card names that stand alone in a text.
card_tokens : Str -> List(U64)
card_tokens = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if (b >= 48 and b <= 57) or (b >= 97 and b <= 122) or (b >= 65 and b <= 90) { b } else { 32 })
    words = Str.split_on(bytes_to_str(bytes), " ")
    List.keep_if(List.map(words, parse_card), |c| c < 48)
}

## Hidden cards: every card the records name is on the field or captured.
hides_hands : Model -> Bool
hides_hands = |model| {
    public = List.fold(model.captured, model.field, |acc, l| List.concat(acc, l))
    List.all(card_tokens(records(model)), |c| holds(public, c))
}

# The deck: twelve months of four, five brights, nine animals, ten ribbons
# and twenty-four plain cards; names round-trip.
expect List.all(seq(48), |c| parse_card(card_name(c)) == c) and card_name(40) == "11a" and parse_card("12D") == 47
expect parse_card("13a") == 48 and parse_card("1e") == 48 and parse_card("0a") == 48 and parse_card("a") == 48
expect List.len(List.keep_if(seq(48), |c| kind(c) == 0)) == 5 and List.len(List.keep_if(seq(48), |c| kind(c) == 1)) == 9
expect List.len(List.keep_if(seq(48), |c| kind(c) == 2)) == 10 and List.len(List.keep_if(seq(48), |c| kind(c) == 3)) == 24
expect shown(sake) == "9a:sake" and shown(rain_man) == "11a:rainman" and month(47) == 11

# Yaku.
expect points("1a 3a 8a") == 5 and points("1a 3a 8a 11a") == 7 and points("1a 3a 8a 12a") == 8 and points("1a 3a 8a 11a 12a") == 10
expect points("1a 3a 11a") == 0 and points("1a 3a") == 0
expect points("3a 9a") == 5 and points("8a 9a") == 5 and points("3a 8a 9a") == 10
expect points("6a 7a 10a") == 5 and points("2a 6a 7a 10a") == 6 and points("2a 4a 6a 7a 10a") == 8
expect points("1b 2b 3b") == 5 and points("6b 9b 10b") == 5 and points("1b 2b 3b 4b 5b") == 8 and points("1b 2b 3b 6b 9b 10b") == 18
expect points("1c 1d 2c 2d 3c 3d 4c 4d 5c 5d") == 1 and points("1c 1d 2c 2d 3c 3d 4c 4d 5c 9a") == 1 and points("1c 1d 2c 2d 3c 3d 4c 4d 5c") == 0
expect yaku_text(cards("1a 3a 8a 9a")) == "three brights 5, flower viewing 5, moon viewing 5" and yaku_text([]) == "none"

# A deal: eight each, eight on the field, 24 in the pile, every card once,
# no whole month on the field, and the same seed deals the same cards.
expect {
    m = init(42)
    every = List.fold(m.hands, List.concat(m.field, m.pile), |acc, h| List.concat(acc, h))
    List.all(m.hands, |h| List.len(h) == 8) and List.len(m.field) == 8 and List.len(m.pile) == 24
    and sort_cards(every) == seq(48) and !(has_four(m.field))
    and m.turn == 0 and m.dealer == 0 and m.round == 1
    and init(42).hands == m.hands and init(43).hands != m.hands
    and has_four(cards("1a 1b 1c 1d 2a"))
}

# Matching: one match is taken, two need a choice, three are all taken,
# none goes to the field; then the drawn card matches the same way.
expect {
    m = at_turn(["1c 2c 4d 5c", "9c 9d"], "1a 2a 2b 3c 4a 4b 4c 8c", "12b 6a")
    one = run(m, ["as p1", "play 1c"])
    pick = run(m, ["as p1", "play 2c 2b"])
    all = run(m, ["as p1", "play 4d"])
    lone = run(m, ["as p1", "play 5c"])
    list_at(one.captured, 0) == cards("1a 1c") and holds(one.field, parse_card("12b")) and one.turn == 1 and one.pile == cards("6a")
    and hand_of(one, 0) == cards("2c 4d 5c")
    and run(m, ["as p1", "play 2c"]).last_msg == "ERROR: choose_a_match"
    and run(m, ["as p1", "play 2c 3c"]).last_msg == "ERROR: not_a_match"
    and list_at(pick.captured, 0) == cards("2b 2c") and holds(pick.field, parse_card("2a"))
    and list_at(all.captured, 0) == cards("4a 4b 4c 4d")
    and list_at(lone.captured, 0) == [] and holds(lone.field, parse_card("5c"))
    and run(m, ["as p1", "play 9c"]).last_msg == "ERROR: not_in_hand"
    and run(m, ["as p1", "play 13a"]).last_msg == "ERROR: unknown_card"
    and run(m, ["as p2", "play 9c"]).last_msg == "ERROR: not_your_turn"
}

expect {
    m = run(at_turn(["5c", "9c"], "6b 6c", "6a"), ["as p1", "play 5c"])
    list_at(m.captured, 0) == cards("6a 6b") and m.field == cards("5c 6c")
}

# A turn that makes a yaku asks for koi-koi or stop.
expect {
    base_model = at_turn(["8a 5c", "9c 9d"], "8c", "12b")
    m = { ..base_model, captured: [cards("1a 3a"), []], rounds_total: 1 }
    d = run(m, ["as p1", "play 8a"])
    stopped = run(d, ["stop"])
    kept = run(d, ["koikoi"])
    d.phase == "decide" and d.turn == 0
    and run(d, ["play 5c"]).last_msg == "ERROR: say_koikoi_or_stop"
    and run(m, ["as p1", "koikoi"]).last_msg == "ERROR: nothing_to_decide"
    and stopped.phase == "done" and stopped.scores == [5, 0] and stopped.winner == 0
    and kept.phase == "play" and kept.turn == 1 and bool_at(kept.called, 0) and at(kept.base, 0) == 5
}

# A yaku made with the last card in hand stops at once.
expect {
    base_model = at_turn(["8a", "9c"], "8c", "12b")
    m = run({ ..base_model, captured: [cards("1a 3a"), []], rounds_total: 1 }, ["as p1", "play 8a"])
    m.phase == "done" and m.scores == [5, 0]
}

# Stops double at 7 or more and again after the other seat's koi-koi.
expect {
    m = at_turn(["", ""], "", "")
    stop_value({ ..m, captured: [[], cards("1a 3a 8a")] }, 1) == 5
    and stop_value({ ..m, captured: [[], cards("1a 3a 8a")], called: [Bool.True, Bool.False] }, 1) == 10
    and stop_value({ ..m, captured: [[], cards("1a 3a 8a 12a")] }, 1) == 16
    and stop_value({ ..m, captured: [[], cards("1a 3a 8a 12a")], called: [Bool.True, Bool.False] }, 1) == 32
}

# Rounds: a scoreless round keeps the dealer, a winner deals next, and the
# match ends with the higher total or a tie.
expect {
    m = at_turn(["5c", ""], "", "12b")
    blank = run({ ..m, rounds_total: 2 }, ["as p1", "play 5c"])
    won = end_round({ ..m, rounds_total: 3, captured: [[], cards("1a 3a 8a")] }, 1, "STOP p2")
    tie = end_round({ ..m, rounds_total: 1, scores: [3, 3] }, none, "LAST p1")
    blank.round == 2 and blank.scores == [0, 0] and blank.dealer == 0 and blank.turn == 0
    and won.round == 2 and won.dealer == 1 and won.turn == 1 and won.scores == [0, 5]
    and tie.phase == "done" and tie.winner == none and outcome_text(tie) == "tie"
}

# Bots play whole matches to the end.
expect {
    done = bot_steps(run(init(5), ["new 42 3"]), 200)
    done.phase == "done" and done.round == 3 and List.len(done.moves) >= 27
    and run(done, ["as p1", "stop"]).last_msg == "ERROR: game_over"
}

expect {
    done = bot_steps(init(9), 500)
    done.phase == "done" and done.round == 12 and outcome_text(done) != "in_progress"
}

# Views: a seat sees its own hand; the field and captures are public;
# records never name a card in a hand or the pile.
expect {
    m = init(42)
    (List.first(projection(m, "p2")) ?? "") == "your hand: ${cards_text(hand_of(m, 1))}"
    and !(List.any(projection(m, "spectator"), |l| Str.starts_with(l, "your hand")))
    and List.any(projection(m, "spectator"), |l| l == "field: ${cards_text(m.field)}")
}

expect {
    walk = List.fold(seq(120), { m: run(init(5), ["new 42 3"]), ok: Bool.True }, |acc, _| {
        next = bot_step(acc.m)
        { m: next, ok: acc.ok and hides_hands(next) }
    })
    walk.ok
}

# Snapshot and restore replay the moves at every step, and a restored
# match ends the same way; a move list that does not replay is refused.
## Steps the bots `count` times and checks that a restore at every step
## matches the game it came from.
replays_each_step : Model, U64 -> Bool
replays_each_step = |model, count|
    if count == 0 {
        Bool.True
    } else {
        next = bot_step(model)
        back = restore(snapshot(next))
        (back.hands == next.hands and back.field == next.field and back.captured == next.captured and back.moves == next.moves and back.phase == next.phase and back.turn == next.turn) and replays_each_step(next, count - 1)
    }

expect {
    opening = run(init(5), ["new 11 2"])
    walked = bot_steps(opening, 60)
    whole = bot_steps(walked, 100)
    resumed = bot_steps(restore(snapshot(walked)), 100)
    replays_each_step(opening, 60) and whole.phase == "done" and resumed.scores == whole.scores and resumed.winner == whole.winner
}

expect restore("not json").seed == 1 and restore("{\"v\":\"KOIKOI-1\",\"seed\":9,\"rounds\":2,\"moves\":[\"p2 play 1a\"],\"viewer\":\"p1\",\"steps\":1,\"last_msg\":\"\"}").seed == 1

# Commands.
expect {
    m = init(42)
    run(m, ["as p3"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["as spectator", "stop"]).last_msg == "ERROR: spectators_cannot_play"
    and Str.starts_with(run(m, ["frob"]).last_msg, "ERROR: unknown_command")
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["new 5 13"]).last_msg == "ERROR: invalid_rounds"
    and run(m, ["new 5 2"]).rounds_total == 2
    and run(m, ["quit"]).last_msg == "BYE koi-koi"
    and Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS")
    and run(m, ["help"]).steps == m.steps + 1
}
