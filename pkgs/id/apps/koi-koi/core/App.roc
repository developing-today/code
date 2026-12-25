import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel

## koi-koi: Koi-Koi on the 48-card hanafuda deck, solo against a fair CPU
## in seat `p2` by default, or hotseat for two humans (`hotseat`, or
## `as p2` to take the second seat over). Match a card from the hand, then
## the top of the draw pile, to a field card of the same month; captured
## cards build yaku, and a seat that makes or betters a yaku chooses to
## stop for its points or call koi-koi and play on. The CPU acts inside
## `update` through the same move handler as a human and judges only from
## its own hand and public information (field, captures, scores, counts):
## never the other hand or the pile order.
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
##   The higher total wins; equal totals tie. After the match, `next` starts
##   a fresh match one round longer (up to twelve) on the next seed, and
##   `restart` replays the same seed, length and mode.
## - `hint` suggests a play (or a stop/koi-koi call) from the same fair
##   judgement the CPU uses. Plain-word aliases (`koi-koi`, `bank`, `tip`,
##   a bare card name, ...) are canonicalised before they reach the move
##   list, so snapshots and replays stay canonical. Every view ends with a
##   button row, `[Hint] [Koi-Koi] [Stop] [Next] [Restart] [Help]`, whose
##   labels are commands the host controls can send as-is.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; the field and captured cards are public, and
##   nobody sees the pile. In solo mode `as p2` would reveal the CPU hand,
##   so it hands the seat to a human instead (hotseat).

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
    mode : Str,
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
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, default_rounds, "p1", "solo")

new_match : U64, U64, Str, Str -> Model
new_match = |seed, rounds_total, viewer, mode| {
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
        mode: mode,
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
card_name = |c| "${U64.to_str(month(c) + 1)}${RocText.text_of([List.get(Str.to_utf8("abcd"), c % 4) ?? 97])}"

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
sort_cards = |list| List.keep_if(RocList.indices(48), |c| holds(list, c))

cards_text : List(U64) -> Str
cards_text = |list| if List.is_empty(list) { "(none)" } else { Str.join_with(List.map(list, shown), " ") }

shuffled : U64, U64 -> List(U64)
shuffled = |seed, salt| Cards.draw_order(RocList.indices(48), Rng.step(seed * 2654435761 + salt * 40503 + 17)).deck

## A field holding all four cards of one month.
has_four : List(U64) -> Bool
has_four = |field| List.any(RocList.indices(12), |m| List.len(List.keep_if(field, |c| month(c) == m)) == 4)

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
    hand_lists = RocList.replace_at(RocList.replace_at([[], []], dealer, sort_cards(List.take_first(order, 8))), other, sort_cards(List.sublist(order, { start: 8, len: 8 })))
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
    { ..logged, last_msg: "DEAL round ${U64.to_str(round)} of ${U64.to_str(model.rounds_total)} (${model.mode}) TURN ${seat_name(dealer)} play; goal: lead after ${U64.to_str(model.rounds_total)} rounds" }
}

fresh_order : U64, U64, U64 -> List(U64)
fresh_order = |seed, round, tries| {
    order = shuffled(seed, round * 64 + tries)
    if tries < 40 and has_four(List.sublist(order, { start: 16, len: 8 })) { fresh_order(seed, round, tries + 1) } else { order }
}

# --- Command dispatch --------------------------------------------------------

## Plain-word aliases, canonicalised before dispatch so the move list and
## snapshots only ever hold the canonical verbs.
canonical_command : Str -> Str
canonical_command = |command| {
    if command == "koi-koi" or command == "koi" or command == "call" {
        "koikoi"
    } else if command == "bank" or command == "stand" {
        "stop"
    } else if command == "lay" or command == "throw" or command == "discard" or command == "match" {
        "play"
    } else if command == "tip" or command == "suggest" {
        "hint"
    } else if command == "continue" or command == "again" {
        "next"
    } else if command == "reset" or command == "rematch" {
        "restart"
    } else if command == "cpu" or command == "single" {
        "solo"
    } else if command == "versus" or command == "two-player" or command == "2p" {
        "hotseat"
    } else if command == "scores" or command == "status" {
        "score"
    } else {
        command
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    command = canonical_command(cmd.command)
    moved = match command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "play" => act(model, acting_seat(model), "play ${arg(cmd.args, 0)} ${arg(cmd.args, 1)}")
        "koikoi" => act(model, acting_seat(model), "koikoi")
        "stop" => act(model, acting_seat(model), "stop")
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "restart" => handle_restart(model)
        "solo" => handle_mode(model, "solo")
        "hotseat" => handle_mode(model, "hotseat")
        "score" => { ..model, last_msg: "SCORE ${scores_text(model.scores)} round ${U64.to_str(model.round)} of ${U64.to_str(model.rounds_total)}; ${leader_text(model.scores)}" }
        "new" => handle_new(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE koi-koi" }
        _ =>
            if parse_card(command) < 48 {
                act(model, acting_seat(model), "play ${command} ${arg(cmd.args, 0)}")
            } else {
                { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
            }
    }
    next = if command == "" or command == "quit" or Str.starts_with(moved.last_msg, "ERROR") { moved } else { cpu_drive(moved, 40) }
    if command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: play <card> [<field card>] (or just the card, e.g. 3a) | koikoi (koi-koi) | stop (bank) | hint | next (new match after this one, a round longer) | restart (same seed, length and mode) | solo | hotseat | as p1|p2|spectator | new [seed] [rounds] | score | help | quit. Solo is the default: you are p1, the cpu is p2. Cards are a month and a letter from the best card down: 1a is the crane, 11a the rain man"

## In solo mode `as p2` would reveal the CPU hand, so it hands the seat
## to a human instead: the match becomes hotseat.
handle_as : Model, Str -> Model
handle_as = |model, who| {
    if who == "p2" and model.mode == "solo" {
        { ..model, viewer: who, mode: "hotseat", last_msg: "VIEWER p2 hotseat: you take the second seat, cpu off (solo turns it back on)" }
    } else if seat_index(who) < seats or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_mode : Model, Str -> Model
handle_mode = |model, mode| {
    if mode == "solo" {
        { ..model, mode: mode, viewer: "p1", last_msg: "MODE solo: you are p1, cpu is p2" }
    } else {
        { ..model, mode: mode, last_msg: "MODE hotseat: both seats human, switch with as p1 / as p2" }
    }
}

## The viewer a fresh match keeps: never the CPU seat in solo mode.
kept_viewer : Model -> Str
kept_viewer = |model| if model.mode == "solo" and model.viewer == "p2" { "p1" } else { model.viewer }

handle_new : Model, Str, Str -> Model
handle_new = |model, seed_text, rounds_text| {
    if seed_text == "" {
        fresh = new_match(next_seed(model.seed), model.rounds_total, kept_viewer(model), model.mode)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    } else {
        seed = RocText.digits_u64_or(seed_text, 12, 0)
        total = if rounds_text == "" { default_rounds } else { RocText.digits_u64_or(rounds_text, 12, 0) }
        if seed == 0 {
            { ..model, last_msg: "ERROR: invalid_seed" }
        } else if total < 1 or total > 12 {
            { ..model, last_msg: "ERROR: invalid_rounds" }
        } else {
            fresh = new_match(if seed % 1000000007 == 0 { 1 } else { seed % 1000000007 }, total, kept_viewer(model), model.mode)
            { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
        }
    }
}

next_seed : U64 -> U64
next_seed = |seed| {
    bumped = (seed + 1) % 1000000007
    if bumped == 0 { 1 } else { bumped }
}

## After the match: a fresh one on the next seed, one round longer until
## the full twelve. Mid-match it refuses rather than abandoning the game.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "done" {
        { ..model, last_msg: "ERROR: match_not_over (next starts a new match once this one ends; restart replays this setup)" }
    } else {
        total = if model.rounds_total < 12 { model.rounds_total + 1 } else { 12 }
        fresh = new_match(next_seed(model.seed), total, kept_viewer(model), model.mode)
        { ..fresh, last_msg: "NEXT match: ${U64.to_str(total)} rounds on seed ${U64.to_str(fresh.seed)}. ${fresh.last_msg}" }
    }
}

## Replay the same setup: seed, match length, mode and viewer preserved.
handle_restart : Model -> Model
handle_restart = |model| {
    fresh = new_match(model.seed, model.rounds_total, kept_viewer(model), model.mode)
    { ..fresh, last_msg: "RESTART same setup (seed ${U64.to_str(model.seed)}, ${U64.to_str(model.rounds_total)} rounds, ${model.mode}). ${fresh.last_msg}" }
}

leader_text : List(U64) -> Str
leader_text = |scores| {
    first = at(scores, 0)
    second = at(scores, 1)
    if first > second {
        "p1 leads by ${U64.to_str(first - second)}"
    } else if second > first {
        "p2 leads by ${U64.to_str(second - first)}"
    } else {
        "tied"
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
                hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |x| x != c)),
                field: second.field,
                pile: List.drop_first(model.pile, 1),
                captured: RocList.replace_at(model.captured, seat, caps),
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
        called = log({ ..model, called: RocList.replace_at(model.called, seat, Bool.True), base: RocList.replace_at(model.base, seat, pts), phase: "play", turn: nxt }, "${seat_name(seat)} calls koi-koi at ${U64.to_str(pts)}")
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
    scores = if seat < seats { RocList.replace_at(model.scores, seat, at(model.scores, seat) + gained) } else { model.scores }
    line = if seat < seats { "${seat_name(seat)} scores ${U64.to_str(gained)}" } else { "no score" }
    scored = log({ ..model, scores: scores }, "round ${U64.to_str(model.round)}: ${line}; ${scores_text(scores)}")
    next_dealer = if seat < seats { seat } else { model.dealer }
    if model.round >= model.rounds_total {
        top = at(scores, 0)
        winner = if top > at(scores, 1) { 0 } else if at(scores, 1) > top { 1 } else { none }
        result = if winner < none { "${seat_name(winner)} wins" } else { "tie" }
        banner = if winner >= none {
            "TIE"
        } else if model.mode == "solo" and winner == 0 {
            "YOU WIN"
        } else if model.mode == "solo" {
            "CPU WINS"
        } else {
            "${seat_name(winner)} WINS"
        }
        finished = log({ ..scored, phase: "done", winner: winner }, "game over: ${result}")
        { ..finished, last_msg: "${said} ROUND ${line} GAME OVER: ${banner} ${scores_text(scores)} - next for a new match, restart to replay this setup" }
    } else {
        dealt = deal(scored, next_dealer)
        { ..dealt, last_msg: "${said} ROUND ${line} ${scores_text(scores)} ${dealt.last_msg}" }
    }
}

scores_text : List(U64) -> Str
scores_text = |scores| Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${U64.to_str(at(scores, s))}"), " ")

# --- CPU opponent and hint -------------------------------------------------------
#
# Fair by construction: the judgement below reads only the acting seat's own
# hand plus public information - the field, both captured piles, the called
# flags, the scores and card counts. It never reads the other seat's hand
# cards or the pile's contents, and the drawn card is treated as unknown.
# Deterministic: ties keep the earliest card in the sorted hand.

## What a card is worth holding: brights most, then the named animals and
## ribbons, plain cards least.
card_value : U64 -> U64
card_value = |c| {
    if c == sake {
        16
    } else if kind(c) == 0 {
        if c == rain_man { 24 } else { 30 }
    } else if kind(c) == 1 {
        if holds(ino, c) { 15 } else { 12 }
    } else if kind(c) == 2 {
        if holds(poetry, c) or holds(blues, c) { 13 } else { 10 }
    } else {
        3
    }
}

cap_at : U64, U64 -> U64
cap_at = |value, limit| if value > limit { limit } else { value }

## Progress toward yaku in a captured pile, beyond the points already made.
progress_of : List(U64) -> U64
progress_of = |caps| {
    animals = List.len(List.keep_if(caps, |c| kind(c) == 1))
    ribbons = List.len(List.keep_if(caps, |c| kind(c) == 2))
    plain = List.len(List.keep_if(caps, |c| kind(c) == 3 or c == sake))
    sets = count_in(caps, brights) * 16 + count_in(caps, ino) * 12 + count_in(caps, poetry) * 10 + count_in(caps, blues) * 10
    cups = (if holds(caps, sake) { 8 } else { 0 }) + (if holds(caps, curtain) { 6 } else { 0 }) + (if holds(caps, moon) { 6 } else { 0 })
    counts = cap_at(animals, 5) * 3 + cap_at(ribbons, 5) * 3 + cap_at(plain, 10)
    sets + cups + counts
}

## How much taking `c` off the field denies the other seat, judged from
## their public captures: the third bright, the last ribbon of a set, the
## sake cup's partners, the fifth animal, and so on.
denial_of : List(U64), U64 -> U64
denial_of = |opp_caps, c| {
    lights = count_in(opp_caps, brights)
    animals = List.len(List.keep_if(opp_caps, |x| kind(x) == 1))
    ribbons = List.len(List.keep_if(opp_caps, |x| kind(x) == 2))
    plain = List.len(List.keep_if(opp_caps, |x| kind(x) == 3 or x == sake))
    lights_part = if kind(c) == 0 and lights >= 2 { 25 } else if kind(c) == 0 and lights == 1 { 8 } else { 0 }
    sets_part = (if holds(poetry, c) and count_in(opp_caps, poetry) == 2 { 25 } else { 0 }) + (if holds(blues, c) and count_in(opp_caps, blues) == 2 { 25 } else { 0 }) + (if holds(ino, c) and count_in(opp_caps, ino) == 2 { 25 } else { 0 })
    cups_part = (if (c == curtain or c == moon) and holds(opp_caps, sake) { 20 } else { 0 }) + (if c == sake and (holds(opp_caps, curtain) or holds(opp_caps, moon)) { 20 } else { 0 })
    counts_part = (if kind(c) == 1 and animals == 4 { 10 } else { 0 }) + (if kind(c) == 2 and ribbons == 4 { 10 } else { 0 }) + (if (kind(c) == 3 or c == sake) and plain == 9 { 6 } else { 0 })
    lights_part + sets_part + cups_part + counts_part
}

## Score one candidate play for `seat`. Yaku points made dominate, then the
## value and progress of what is captured and what it denies; discarding a
## good card to the field, where the other seat may take it, is penalised.
play_score : Model, U64, U64, U64 -> U64
play_score = |model, seat, c, target| {
    caps = list_at(model.captured, seat)
    opp_caps = list_at(model.captured, (seat + 1) % seats)
    result = lay(model.field, c, target)
    new_caps = List.concat(caps, result.taken)
    points_gain = points_of(new_caps) - points_of(caps)
    taken_value = List.fold(result.taken, 0.U64, |acc, x| acc + card_value(x))
    denial = List.fold(List.drop_first(result.taken, 1), 0.U64, |acc, x| acc + denial_of(opp_caps, x))
    mate_kept = List.any(hand_of(model, seat), |x| x != c and month(x) == month(c))
    discard_penalty = if List.is_empty(result.taken) { card_value(c) * 2 + (if kind(c) <= 2 { 10 } else { 0 }) } else { 0 }
    pair_bonus = if List.is_empty(result.taken) and mate_kept { 4 } else { 0 }
    1000 + points_gain * 100 + taken_value + (progress_of(new_caps) - progress_of(caps)) + denial + pair_bonus - discard_penalty
}

Choice : { card : U64, target : U64, score : U64 }

## The best play for `seat` by the judgement above; `target` is 48 when the
## card captures nothing. With two matches both are weighed.
cpu_choice : Model, U64 -> Choice
cpu_choice = |model, seat| {
    List.fold(hand_of(model, seat), { card: 48, target: 48, score: 0 }, |best, c| {
        found = matches(model.field, c)
        targets = if List.len(found) == 2 { found } else { [List.first(found) ?? 48] }
        List.fold(targets, best, |champion, target| {
            score = play_score(model, seat, c, target)
            if score > champion.score { { card: c, target: target, score: score } } else { champion }
        })
    })
}

choice_text : Choice -> Str
choice_text = |choice| if choice.target < 48 { "play ${card_name(choice.card)} ${card_name(choice.target)}" } else { "play ${card_name(choice.card)}" }

## Yaku a captured pile is one card from, for warnings.
near_yaku : List(U64) -> List(Str)
near_yaku = |caps| {
    animals = List.len(List.keep_if(caps, |c| kind(c) == 1))
    ribbons = List.len(List.keep_if(caps, |c| kind(c) == 2))
    plain = List.len(List.keep_if(caps, |c| kind(c) == 3 or c == sake))
    parts = [
        if count_in(caps, brights) == 2 { ["two brights"] } else { [] },
        if count_in(caps, poetry) == 2 { ["two poetry ribbons"] } else { [] },
        if count_in(caps, blues) == 2 { ["two blue ribbons"] } else { [] },
        if count_in(caps, ino) == 2 { ["two of boar, deer, butterflies"] } else { [] },
        if holds(caps, sake) and !(holds(caps, curtain)) { ["sake cup waits for the curtain"] } else { [] },
        if holds(caps, sake) and !(holds(caps, moon)) { ["sake cup waits for the moon"] } else { [] },
        if holds(caps, curtain) and !(holds(caps, sake)) { ["curtain waits for the sake cup"] } else { [] },
        if holds(caps, moon) and !(holds(caps, sake)) { ["moon waits for the sake cup"] } else { [] },
        if animals == 4 { ["four animals"] } else { [] },
        if ribbons == 4 { ["four ribbons"] } else { [] },
        if plain == 9 { ["nine plain cards"] } else { [] },
    ]
    List.fold(parts, [], |acc, part| List.concat(acc, part))
}

## Should `seat`, having just made or bettered a yaku, stop? Banks a stop
## that wins the match, at 7 points or more (where it doubles), against an
## opponent who called koi-koi (where it doubles again), or with few cards
## left to improve on; gambles on koi-koi with a small yaku and cards in
## hand, and when stopping would still lose the match.
cpu_should_stop : Model, U64 -> Bool
cpu_should_stop = |model, seat| {
    opp = (seat + 1) % seats
    pts = points_of(list_at(model.captured, seat))
    value = stop_value(model, seat)
    cards_left = List.len(hand_of(model, seat))
    final_round = model.round >= model.rounds_total
    if cards_left <= 1 {
        Bool.True
    } else if final_round and at(model.scores, seat) + value > at(model.scores, opp) {
        Bool.True
    } else if final_round and at(model.scores, seat) + value <= at(model.scores, opp) {
        Bool.False
    } else if pts >= 7 {
        Bool.True
    } else if bool_at(model.called, opp) {
        Bool.True
    } else if cards_left <= 2 {
        Bool.True
    } else if pts >= 5 and cards_left <= 3 {
        Bool.True
    } else {
        Bool.False
    }
}

## Let the CPU (seat p2 in solo mode) move until the turn comes back to the
## human or the match ends, through the same `act` handler a human move
## uses, so its moves land in the move list and replay like any other. The
## fuel bound is far above any real chain: a play, a decision, a new round
## the CPU deals and leads, and so on.
cpu_drive : Model, U64 -> Model
cpu_drive = |model, fuel| {
    if model.mode != "solo" or model.phase == "done" or model.turn != 1 or fuel == 0 {
        model
    } else {
        move = if model.phase == "decide" {
            if cpu_should_stop(model, 1) { "stop" } else { "koikoi" }
        } else {
            choice = cpu_choice(model, 1)
            if choice.card >= 48 { "" } else { choice_text(choice) }
        }
        if move == "" {
            model
        } else {
            acted = act(model, 1, move)
            combined = { ..acted, last_msg: "${model.last_msg} | CPU ${acted.last_msg}" }
            if Str.starts_with(acted.last_msg, "ERROR") { combined } else { cpu_drive(combined, fuel - 1) }
        }
    }
}

## A suggested play or call for the viewing seat, from the CPU's judgement.
handle_hint : Model -> Model
handle_hint = |model| {
    idx = acting_seat(model)
    if model.phase == "done" {
        { ..model, last_msg: "HINT match over: next for a new match, restart to replay this setup" }
    } else if idx >= seats {
        { ..model, last_msg: "HINT spectator: as p1 to play solo against the cpu, or hotseat for two humans" }
    } else if model.turn != idx {
        { ..model, last_msg: "HINT waiting for ${seat_name(model.turn)}" }
    } else if model.phase == "decide" {
        suggested = if cpu_should_stop(model, idx) { "stop" } else { "koikoi" }
        opp_called = if bool_at(model.called, (idx + 1) % seats) { "; the other seat called koi-koi, so stopping doubles" } else { "" }
        { ..model, last_msg: "HINT suggested ${suggested}: stop banks ${U64.to_str(stop_value(model, idx))} now (${yaku_text(list_at(model.captured, idx))}); koikoi risks it with ${U64.to_str(List.len(hand_of(model, idx)))} cards left${opp_called}" }
    } else {
        choice = cpu_choice(model, idx)
        if choice.card >= 48 {
            { ..model, last_msg: "HINT no cards in hand" }
        } else {
            result = lay(model.field, choice.card, choice.target)
            new_caps = List.concat(list_at(model.captured, idx), result.taken)
            gain = points_of(new_caps) - points_of(list_at(model.captured, idx))
            gain_text = if gain > 0 { ", making yaku worth ${U64.to_str(points_of(new_caps))}" } else { "" }
            { ..model, last_msg: "HINT ${choice_text(choice)} (${lay_text(choice.card, result.taken)}${gain_text})" }
        }
    }
}

# --- Projection ----------------------------------------------------------------

## The button row every view ends with; each label is a command (through
## the aliases) the host default-controls deck, text box or terminal can
## send as-is.
button_row : Str
button_row = "[Hint] [Koi-Koi] [Stop] [Next] [Restart] [Help]"

## A warning about one seat's public captures: a koi-koi already called, a
## yaku being decided on, or a yaku one card away. "" when there is none.
warning_text : Model, U64 -> Str
warning_text = |model, seat| {
    caps = list_at(model.captured, seat)
    pts = points_of(caps)
    near = near_yaku(caps)
    if bool_at(model.called, seat) {
        "warning: ${seat_name(seat)} called koi-koi at ${U64.to_str(at(model.base, seat))} (${yaku_text(caps)}); stopping against them doubles, and if they better it they may stop"
    } else if pts > at(model.base, seat) {
        "warning: ${seat_name(seat)} holds yaku worth ${U64.to_str(pts)} (${yaku_text(caps)}) and is deciding"
    } else if !(List.is_empty(near)) {
        "warning: ${seat_name(seat)} near yaku: ${Str.join_with(near, ", ")}"
    } else {
        ""
    }
}

## The lines one viewer may see: only that seat's hand; the field and the
## captured cards are public. Goal, leader, warnings and the button row
## are part of every projection.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    held = Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    calls = List.keep_if(RocList.indices(seats), |s| bool_at(model.called, s))
    called_text = if List.is_empty(calls) { "none" } else { Str.join_with(List.map(calls, seat_name), " ") }
    mode_text = if model.mode == "solo" { "solo: you are p1, cpu is p2" } else { "hotseat: both seats human" }
    warned_seats = if idx < seats { [(idx + 1) % seats] } else { [0, 1] }
    warnings = List.keep_if(List.map(warned_seats, |s| warning_text(model, s)), |line| line != "")
    result_line = if model.phase == "done" {
        [if model.winner < none { "match over: ${seat_name(model.winner)} wins ${scores_text(model.scores)} - next for a new match, restart to replay this setup" } else { "match over: tie ${scores_text(model.scores)} - next for a new match, restart to replay this setup" }]
    } else {
        []
    }
    public = List.concat(
        List.concat(
            [
                "scores: ${scores_text(model.scores)} (round ${U64.to_str(model.round)} of ${U64.to_str(model.rounds_total)}, ${seat_name(model.dealer)} dealt)",
                "goal: lead after ${U64.to_str(model.rounds_total)} rounds | leader: ${leader_text(model.scores)} | ${mode_text}",
                "field: ${cards_text(model.field)}",
                "pile: ${U64.to_str(List.len(model.pile))} cards; hands: ${held}; koi-koi called: ${called_text}",
            ],
            List.map(RocList.indices(seats), |s| "${seat_name(s)} took: ${cards_text(list_at(model.captured, s))} | yaku: ${yaku_text(list_at(model.captured, s))}"),
        ),
        List.concat(List.concat(warnings, result_line), [button_row]),
    )
    if idx >= seats {
        public
    } else {
        prompt = if model.phase == "done" {
            ["match over: next for a new match, restart to replay this setup"]
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.phase == "decide" {
            ["your turn: stop banks ${U64.to_str(stop_value(model, idx))} now, or koikoi to play on and risk it with ${U64.to_str(List.len(hand_of(model, idx)))} cards left (hint advises)"]
        } else {
            ["your turn: play a card from your hand (hint suggests one)"]
        }
        List.concat(List.concat(["your hand: ${cards_text(hand_of(model, idx))}"], prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase != "done" { "turn=${seat_name(model.turn)}" } else if model.winner < none { "winner=${seat_name(model.winner)}" } else { "winner=tie" }
    "KOIKOI viewer=${model.viewer} mode=${model.mode} round=${U64.to_str(model.round)}/${U64.to_str(model.rounds_total)} phase=${model.phase} ${state} ${scores_text(model.scores)} leader=${leader_text(model.scores)}"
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
        Ui.action("hint", "hint", "Hint"),
        Ui.action("koikoi", "koikoi", "Koi-koi"),
        Ui.action("stop", "stop", "Stop"),
        Ui.action("next", "next", "Next"),
        Ui.action("restart", "restart", "Restart"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## The last message as records may carry it: the play-by-play itself can
## name a hinted hand card, the help text's example cards, or last round's
## played cards after a redeal in the same update, so records carry the
## card-free status summary instead.
public_msg : Model -> Str
public_msg = |model| status_line(model)

## Records carry only public facts: the field, the captured cards, counts,
## yaku, scores and the journal. No card in a hand or the pile appears.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("koi-koi") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "mode", value: RocJson.String(model.mode) },
    { key: "round", value: num(model.round) },
    { key: "rounds_total", value: num(model.rounds_total) },
    { key: "leader", value: RocJson.String(leader_text(model.scores)) },
    { key: "dealer", value: RocJson.String(seat_name(model.dealer)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "field", value: RocJson.Array(List.map(model.field, |c| RocJson.String(card_name(c)))) },
    { key: "captured", value: RocJson.Array(List.map(RocList.indices(seats), |s| RocJson.Array(List.map(list_at(model.captured, s), |c| RocJson.String(card_name(c)))))) },
    { key: "yaku", value: RocJson.Array(List.map(RocList.indices(seats), |s| RocJson.String(yaku_text(list_at(model.captured, s))))) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "pile", value: num(List.len(model.pile)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(public_msg(model)) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("koi-koi") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(seat_names) },
            { key: "outcome", value: RocJson.String(outcome_text(model)) },
        ]),
    },
]), "{}")

outcome_text : Model -> Str
outcome_text = |model| if model.phase != "done" { "in_progress" } else if model.winner < none { seat_name(model.winner) } else { "tie" }

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed, the match length, the mode and the accepted
## moves (the CPU's included, since it moves through the same handler);
## restore replays them, so every round is the one the seed dealt and no
## snapshot can move a card. A move list that does not replay is refused.
## Snapshots from before the CPU have no mode and restore as the hotseat
## game they were.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("KOIKOI-1") },
    { key: "seed", value: num(model.seed) },
    { key: "rounds", value: num(model.rounds_total) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "mode", value: RocJson.String(model.mode) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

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
        if RocJson.get_string_or(obj, "v", "") != "KOIKOI-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            total = RocJson.get_u64_or(obj, "rounds", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            mode = RocJson.get_string_or(obj, "mode", "hotseat")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or total < 1 or total > 12 or List.len(moves) > max_moves or !(seat_index(viewer) < seats or viewer == "spectator") or !(mode == "solo" or mode == "hotseat") {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, total, "p1", mode), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    kept = if mode == "solo" and viewer == "p2" { "p1" } else { viewer }
                    { ..played, viewer: kept, steps: steps, last_msg: RocJson.get_string_or(obj, "last_msg", "") }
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
seat_index = |name| List.fold(RocList.indices(seats), seats, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| List.get(model.hands, seat) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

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
## Hotseat, so a crafted position moves exactly one seat at a time; the
## solo tests below turn the CPU on explicitly.
at_turn : List(Str), Str, Str -> Model
at_turn = |hand_texts, field_text, pile_text| {
    m = init(7)
    {
        ..m,
        mode: "hotseat",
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
bot_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| bot_step(m))

## One human move in a solo match: `p1` plays its first card (naming a
## match when two offer), calls koi-koi while four or more cards are left,
## else stops. The CPU's reply happens inside the same update.
human_step : Model -> Model
human_step = |m| {
    hand = hand_of(m, 0)
    if m.phase == "done" {
        m
    } else if m.phase == "decide" {
        if List.len(hand) >= 4 { run(m, ["koikoi"]) } else { run(m, ["stop"]) }
    } else {
        c = List.first(hand) ?? 0
        found = matches(m.field, c)
        target = if List.len(found) == 2 { " ${card_name(List.first(found) ?? 0)}" } else { "" }
        run(m, ["play ${card_name(c)}${target}"])
    }
}

solo_steps : Model, U64 -> Model
solo_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| human_step(m))

## The card names that stand alone in a text.
card_tokens : Str -> List(U64)
card_tokens = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if (b >= 48 and b <= 57) or (b >= 97 and b <= 122) or (b >= 65 and b <= 90) { b } else { 32 })
    words = Str.split_on(RocText.text_of(bytes), " ")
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
expect List.all(RocList.indices(48), |c| parse_card(card_name(c)) == c) and card_name(40) == "11a" and parse_card("12D") == 47
expect parse_card("13a") == 48 and parse_card("1e") == 48 and parse_card("0a") == 48 and parse_card("a") == 48
expect List.len(List.keep_if(RocList.indices(48), |c| kind(c) == 0)) == 5 and List.len(List.keep_if(RocList.indices(48), |c| kind(c) == 1)) == 9
expect List.len(List.keep_if(RocList.indices(48), |c| kind(c) == 2)) == 10 and List.len(List.keep_if(RocList.indices(48), |c| kind(c) == 3)) == 24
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
    and sort_cards(every) == RocList.indices(48) and !(has_four(m.field))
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
    walk = List.fold(RocList.indices(120), { m: run(init(5), ["new 42 3"]), ok: Bool.True }, |acc, _| {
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

# Solo is the default: the CPU answers inside the same update, through the
# same move list, and never leaves p2 to move.
expect {
    m = { ..at_turn(["5c 6d", "1c 9d"], "1a 8c", "12b 12c"), mode: "solo" }
    after = run(m, ["play 5c"])
    init(42).mode == "solo"
    and after.turn == 0 and after.phase == "play"
    and after.moves == ["p1 play 5c", "p2 play 1c 1a"]
    and list_at(after.captured, 1) == cards("1a 1c 12b 12c")
    and after.field == cards("5c 8c")
    and hand_of(after, 0) == cards("6d") and hand_of(after, 1) == cards("9d")
}

# The CPU judgement is fair: changing only the human hand and the pile
# order cannot change its choice, and it takes the bright on offer.
expect {
    base_model = { ..at_turn(["5c 6d", "1c 9d"], "1a 8c", "12b 12c"), mode: "solo", turn: 1 }
    variant = { ..base_model, hands: [cards("2c 3d"), cards("1c 9d")], pile: cards("4b 5d") }
    cpu_choice(base_model, 1) == cpu_choice(variant, 1)
    and cpu_choice(base_model, 1).card == parse_card("1c")
}

# CPU stop/koi-koi judgement: banks 7 or more, banks against a called
# koi-koi, gambles on a small yaku with cards in hand.
expect {
    rich = { ..at_turn(["5c 6d 7d 8d", "9c"], "", ""), captured: [cards("1a 3a 8a 12a"), []], phase: "decide" }
    small = { ..at_turn(["5c 6d 7d 8d 9d", "9c"], "", ""), captured: [cards("1a 3a 8a"), []], phase: "decide" }
    cpu_should_stop(rich, 0)
    and !(cpu_should_stop(small, 0))
    and cpu_should_stop({ ..small, called: [Bool.False, Bool.True] }, 0)
    and cpu_should_stop({ ..small, hands: [cards("5c"), cards("9c")] }, 0)
}

# A whole solo match against the CPU, then next (a round longer, next
# seed) and restart (same setup preserved). Mid-match next refuses.
expect {
    opening = run(init(5), ["new 42 1"])
    walk = List.fold(RocList.indices(100), { m: opening, ok: Bool.True }, |acc, _| {
        stepped = human_step(acc.m)
        { m: stepped, ok: acc.ok and (stepped.phase == "done" or stepped.turn == 0) }
    })
    done = walk.m
    following = run(done, ["next"])
    replayed = run(done, ["restart"])
    walk.ok and done.phase == "done" and done.round == 1
    and List.any(done.moves, |line| Str.starts_with(line, "p2 "))
    and outcome_text(done) != "in_progress"
    and Str.starts_with(run(opening, ["next"]).last_msg, "ERROR: match_not_over")
    and following.phase == "play" and following.round == 1 and following.rounds_total == 2
    and following.seed == 43 and following.scores == [0, 0] and following.mode == "solo" and following.turn == 0
    and replayed.seed == 42 and replayed.rounds_total == 1 and replayed.mode == "solo"
    and replayed.scores == [0, 0] and replayed.round == 1 and replayed.moves == []
}

# A full twelve-round solo match completes against the CPU.
expect {
    done = solo_steps(init(9), 300)
    done.phase == "done" and done.round == 12 and outcome_text(done) != "in_progress"
    and List.any(done.moves, |line| Str.starts_with(line, "p2 "))
}

# Snapshot round-trip mid solo match (CPU moves included), and a legacy
# snapshot with no mode restores as the hotseat game it was.
expect {
    opening = run(init(5), ["new 11 2"])
    walked = solo_steps(opening, 10)
    back = restore(snapshot(walked))
    whole = solo_steps(walked, 100)
    resumed = solo_steps(back, 100)
    legacy = restore("{\"v\":\"KOIKOI-1\",\"seed\":9,\"rounds\":2,\"moves\":[],\"viewer\":\"p2\",\"steps\":0,\"last_msg\":\"\"}")
    back.mode == "solo" and back.hands == walked.hands and back.field == walked.field
    and back.captured == walked.captured and back.moves == walked.moves
    and back.phase == walked.phase and back.turn == walked.turn
    and whole.phase == "done" and resumed.scores == whole.scores and resumed.winner == whole.winner
    and legacy.mode == "hotseat" and legacy.viewer == "p2" and legacy.round == 1 and legacy.seed == 9
}

# Mode switching: as p2 in solo hands the seat over instead of revealing
# the CPU hand; solo and hotseat switch explicitly.
expect {
    m = init(42)
    taken = run(m, ["as p2"])
    taken.mode == "hotseat" and taken.viewer == "p2"
    and run(taken, ["solo"]).mode == "solo" and run(taken, ["solo"]).viewer == "p1"
    and run(m, ["hotseat"]).mode == "hotseat"
    and run(m, ["cpu"]).mode == "solo"
}

# Hint, aliases and a bare card name, all canonicalised into the move list.
expect {
    m = at_turn(["1c 5c", "9c 9d"], "1a 8c", "12b")
    deciding = { ..at_turn(["5c", "9c"], "8c", "12b"), captured: [cards("1a 3a 8a"), []], phase: "decide", rounds_total: 1 }
    Str.starts_with(run(m, ["hint"]).last_msg, "HINT play 1c")
    and run(m, ["tip"]).last_msg == run(m, ["hint"]).last_msg
    and list_at(run(m, ["1c"]).captured, 0) == cards("1a 1c")
    and run(m, ["1c"]).moves == ["p1 play 1c"]
    and Str.starts_with(run(deciding, ["hint"]).last_msg, "HINT suggested stop: stop banks 5")
    and run(deciding, ["koi-koi"]).phase == "play" and run(deciding, ["koi-koi"]).moves == ["p1 koikoi"]
    and run(deciding, ["bank"]).phase == "done"
    and hides_hands(run(m, ["hint"])) and hides_hands(run(m, ["help"]))
}

# View furniture: goal and leader, a near-yaku warning, the button row.
expect {
    m = { ..init(42), captured: [[], cards("1a 3a")], scores: [3, 7] }
    lines = projection(m, "p1")
    leader_text(m.scores) == "p2 leads by 4" and leader_text([4, 4]) == "tied"
    and List.any(lines, |l| Str.starts_with(l, "goal: lead after 12 rounds | leader: p2 leads by 4"))
    and List.any(lines, |l| Str.starts_with(l, "warning: p2 near yaku: two brights"))
    and List.any(lines, |l| l == "[Hint] [Koi-Koi] [Stop] [Next] [Restart] [Help]")
    and List.any(projection(m, "spectator"), |l| l == button_row)
}
