import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import hidden.HiddenView
import primitives.Cohort

# Crazy Eights: a shedding card game for two to four seats, with per-viewer
# hands, a committed shuffle and a reveal journal at the end of each hand.
#
# Hidden-information game suite (#21455). Each hand shuffles fifty-two cards
# from the match seed and the hand number with a xorshift generator, so
# every peer deals the same cards. Two seats get seven cards each, three or
# four seats five each, and the next card starts the discard pile (an eight
# there goes to the bottom of the stock instead). Seats play in turn from
# the seat after the last hand's starter: a card that matches the suit to
# follow or the rank of the top card, or any eight, which names the next
# suit. A seat that cannot or will not play draws one card, and may then
# play or pass; once the stock is empty a seat with no play passes. The
# first seat to empty its hand takes the value of every card left in the
# other hands (eights 50, court cards 10, aces 1, the rest their number).
# If every seat passes in a row with the stock empty, the hand is blocked
# and the seat holding the least value takes the points instead. The match
# ends when a seat reaches the target (100).
#
# Every view is a projection for one viewer, picked with `as`. A seat sees
# its own hand; other hands and the stock appear only as counts, and the
# records carry no hidden card. The deal publishes the SHA-256 of the
# shuffled deck, and when the hand ends the journal reveals the deck and
# checks it against that commitment.
#
# Inputs: "as 1" (a seat, or "as spectator"), "play 7H", "play 8S D" (an
# eight and the suit it names; suit words like "hearts" work too), "draw",
# "pass", "hint" (the suggested play for the viewer's seat, from its own
# hand only, at most three per match), "cpu" (toggle solo play: every seat
# but the viewer's is played by the computer, and the viewer is locked to
# its seat while it is on), "next" (deal the next hand, or rematch once the
# match is over), "rematch" (a new match at a target fifty higher, capped
# at 300, from the next seed), "new 3" (a new match for two to four seats),
# "reset" (the same seats, target, viewer and cpu setting, redealt) and
# "help". Commands are case-insensitive, a whole bracketed button label
# like "[play 5D]" works as typed, and extra words are rejected with an
# explanation instead of being ignored. Every view ends with a state-aware
# "Buttons: [...]" row whose labels all work exactly as typed. The viewer
# acts for its own seat.

Model : {
    seed : U64,
    seats : U64,
    target : U64,
    hand_no : U64,
    deck : List(U64),
    commit : Str,
    hands : List(List(U64)),
    stock : List(U64),
    pile : List(U64),
    suit : U64,
    turn : U64,
    drawn : Bool,
    passes : U64,
    phase : Str,
    scores : List(U64),
    viewer : Str,
    cpu : Bool,
    hints : U64,
    journal : List(Str),
    result : Str,
    msg : Str,
    difficulty : Str,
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

## No such card, or no such seat.
none_card : U64
none_card = 52

no_seat : U64
no_seat = 99

## The journal keeps this many entries, dropping the oldest.
max_journal : U64
max_journal = 40

default_target : U64
default_target = 100

## A rematch raises the target by fifty, up to this cap.
max_target : U64
max_target = 300

## Hints are capped per match so the suggestion cannot autopilot a game;
## repeating the same hint before acting is free.
max_hints : U64
max_hints = 3

fresh_deck : List(U64)
fresh_deck = List.map_with_index(List.repeat("", 52), |_z, i| i)

shuffle_steps : List(U64)
shuffle_steps = List.map_with_index(List.repeat("", 51), |_z, i| 51 - i)

rank_letters : List(Str)
rank_letters = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"]

suit_letters : List(Str)
suit_letters = ["S", "H", "D", "C"]

init : U64 -> Model
init = |seed| new_match(seed, 2, "1", Bool.False, default_target)

new_match : U64, U64, Str, Bool, U64 -> Model
new_match = |seed, seats, viewer, cpu, target| {
    blank = {
        seed: seed,
        seats: seats,
        target: target,
        hand_no: 0,
        deck: [],
        commit: "",
        hands: [],
        stock: [],
        pile: [],
        suit: 0,
        turn: 0,
        drawn: Bool.False,
        passes: 0,
        phase: "play",
        scores: List.map(seat_list(seats), |_s| 0),
        viewer: viewer,
        cpu: cpu,
        hints: 0,
        journal: [],
        result: "",
        msg: "",
        difficulty: "normal",
    }
    deal(blank, 1)
}

## The deck for hand `hand_no`, shuffled from the match seed.
shuffle : U64, U64 -> List(U64)
shuffle = |seed, hand_no| {
    start = U64.bitwise_xor(seed, U64.shl_wrap(hand_no, 32))
    shuffled = List.fold(
        shuffle_steps,
        { rng: start, cards: fresh_deck },
        |acc, i| {
            next = Rng.step(acc.rng)
            j = next % (i + 1)
            { rng: next, cards: swap_at(acc.cards, i, j) }
        },
    )
    shuffled.cards
}

deal : Model, U64 -> Model
deal = |model, hand_no| {
    seats = model.seats
    deck = shuffle(model.seed, hand_no)
    per = if seats == 2 { 7 } else { 5 }
    hands = List.map(seat_list(seats), |s| List.map_with_index(List.repeat("", per), |_z, k| at(deck, k * seats + s)))
    buried = bury(List.drop_first(deck, per * seats), 4)
    starter = at(buried, 0)
    commit = commitment(hand_no, deck)
    {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commit,
        hands: hands,
        stock: List.drop_first(buried, 1),
        pile: [starter],
        suit: suit_of(starter),
        turn: (hand_no - 1) % seats,
        drawn: Bool.False,
        passes: 0,
        phase: "play",
        journal: push_journal(model.journal, "hand ${hand_no.to_str()} commit ${commit}"),
        result: "",
        msg: "",
    }
}

## Send eights at the front of the stock to the bottom (at most four).
bury : List(U64), U64 -> List(U64)
bury = |cards, left| {
    first = at(cards, 0)
    if left > 0 and rank_of(first) == 8 {
        bury(List.append(List.drop_first(cards, 1), first), left - 1)
    } else {
        cards
    }
}

commitment : U64, List(U64) -> Str
commitment = |hand_no, deck| Blake3.hash_bytes(Str.to_utf8("eights hand ${hand_no.to_str()} deck ${names(deck)}"))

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
id_cohort_base_update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(unbracket(RocText.trim(raw)), " "), |w| w != "")
    cmd = canonical_cmd(lower(part(words, 0)))
    first_arg = part(words, 1)
    second_arg = part(words, 2)
    argc = if List.is_empty(words) { 0 } else { List.len(words) - 1 }
    if List.is_empty(words) {
        fail(model, "type a command (help lists them)")
    } else if !known_cmd(cmd) {
        fail(model, "unknown command '${echo_word(part(words, 0))}' (try: help)")
    } else if !arity_ok(cmd, argc) {
        fail(model, usage_for(cmd, argc))
    } else if cmd == "help" {
        { ..model, msg: help_text }
    } else if cmd == "reset" {
        fresh = new_match(model.seed, model.seats, model.viewer, model.cpu, model.target)
        cpu_loop({ ..fresh, msg: "NOTICE reset: ${model.seats.to_str()} seats, first to ${model.target.to_str()}" })
    } else if cmd == "rematch" or (cmd == "next" and model.phase == "over") {
        if model.phase == "over" {
            rematch(model)
        } else {
            fail(model, "rematch is for after the match (next deals the next hand)")
        }
    } else if cmd == "as" {
        viewer = canonical_viewer(model, first_arg)
        if viewer == "" {
            fail(model, "unknown seat '${echo_word(first_arg)}' (try: as 1 or as spectator)")
        } else if model.cpu and viewer != model.viewer {
            fail(model, "cpu play locks you to seat ${model.viewer} (cpu off to switch seats)")
        } else {
            { ..model, viewer: viewer, msg: "" }
        }
    } else if cmd == "cpu" {
        toggled = !model.cpu
        viewer = if toggled and seat_index(model, model.viewer) == no_seat { "1" } else { model.viewer }
        base = { ..model, cpu: toggled, viewer: viewer, msg: "" }
        if toggled { cpu_loop(base) } else { base }
    } else if cmd == "hint" {
        hint(model)
    } else if cmd == "new" {
        if first_arg == "2" or first_arg == "3" or first_arg == "4" {
            seats = at_digit(first_arg)
            keep = (model.viewer == "spectator" and !model.cpu) or (at_digit(model.viewer) >= 1 and at_digit(model.viewer) <= seats)
            viewer = if keep { model.viewer } else { "1" }
            fresh = new_match(model.seed, seats, viewer, model.cpu, default_target)
            cpu_loop({ ..fresh, msg: "NOTICE new match: ${seats.to_str()} seats, first to ${default_target.to_str()}" })
        } else {
            fail(model, "seats must be 2 to 4 (try: new 3)")
        }
    } else if cmd == "next" {
        if model.phase == "hand_over" {
            cpu_loop(deal(model, model.hand_no + 1))
        } else {
            fail(model, "the hand is not over (next deals after a hand; rematch after the match)")
        }
    } else if model.phase != "play" {
        fail(model, over_text(model))
    } else {
        seat = seat_index(model, model.viewer)
        if seat == no_seat {
            fail(model, "a spectator cannot play")
        } else if seat != model.turn {
            fail(model, "not your turn")
        } else {
            acted = if cmd == "draw" {
                draw_card(model, seat)
            } else if cmd == "pass" {
                pass_turn(model)
            } else {
                play_card(model, seat, first_arg, second_arg)
            }
            if Str.starts_with(acted.msg, "ERROR:") { acted } else { cpu_loop(acted) }
        }
    }
}

help_text : Str
help_text = "HELP play 7H | play 8S D (an eight names S H D C) | draw | pass | hint (3 per match) | cpu | as 1-4 or as spectator | new 2-4 | next | rematch | reset | help"

## Why play commands are refused once a hand or the match has ended.
over_text : Model -> Str
over_text = |model|
    if model.phase == "over" {
        "the match is over (rematch or reset)"
    } else {
        "the hand is over (next deals the next hand)"
    }

## A rematch keeps the seats, viewer and cpu setting, raises the target
## by fifty (capped) and deals from the next seed, so the deck a player
## just memorised from the reveal is not dealt again.
rematch : Model -> Model
rematch = |model| {
    target = rematch_target(model)
    seed = if model.seed == unparsed { 0 } else { model.seed + 1 }
    fresh = new_match(seed, model.seats, model.viewer, model.cpu, target)
    cpu_loop({ ..fresh, msg: "NOTICE rematch: first to ${target.to_str()}" })
}

rematch_target : Model -> U64
rematch_target = |model| if model.target + 50 > max_target { max_target } else { model.target + 50 }

## A whole bracketed button label, typed or tapped, is the command inside
## it: "[play 5D]" and "play 5D" are the same input.
unbracket : Str -> Str
unbracket = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) >= 2 and at_byte(bytes, 0) == 91 and at_byte(bytes, List.len(bytes) - 1) == 93 {
        RocText.trim(RocText.text_of(List.drop_last(List.drop_first(bytes, 1), 1)))
    } else {
        text
    }
}

## Aliases canonicalise to the one command name before anything else, so
## a tape or snapshot never has to know which spelling was typed.
canonical_cmd : Str -> Str
canonical_cmd = |cmd|
    if cmd == "solo" {
        "cpu"
    } else if cmd == "deal" {
        "next"
    } else if cmd == "restart" {
        "reset"
    } else if cmd == "?" {
        "help"
    } else {
        cmd
    }

known_cmd : Str -> Bool
known_cmd = |cmd| List.any(["play", "draw", "pass", "hint", "cpu", "as", "new", "next", "rematch", "reset", "help"], |known| known == cmd)

arity_ok : Str, U64 -> Bool
arity_ok = |cmd, argc|
    if cmd == "play" {
        argc == 1 or argc == 2
    } else if cmd == "as" or cmd == "new" {
        argc == 1
    } else {
        argc == 0
    }

usage_for : Str, U64 -> Str
usage_for = |cmd, argc|
    if cmd == "play" and argc == 0 {
        "play needs a card (try: play 7H or play 8S D)"
    } else if cmd == "play" {
        "play takes a card and, for an eight, a suit (try: play 8S D)"
    } else if cmd == "as" {
        "as needs one seat (try: as 1 or as spectator)"
    } else if cmd == "new" {
        "new needs a seat count (try: new 3)"
    } else {
        "${cmd} takes no extra words (try: ${cmd})"
    }

## A typed word echoed back in an error, bounded so a huge word cannot
## bloat the message (or a snapshot holding it).
echo_word : Str -> Str
echo_word = |word| if List.len(Str.to_utf8(word)) <= 16 { word } else { "..." }

## "spectator"/"spec" in any case, or a seat of this match, canonicalised;
## "" for anything else.
canonical_viewer : Model, Str -> Str
canonical_viewer = |model, word| {
    lowered = lower(word)
    if lowered == "spectator" or lowered == "spec" {
        "spectator"
    } else if seat_index(model, word) != no_seat {
        word
    } else {
        ""
    }
}

draw_card : Model, U64 -> Model
draw_card = |model, seat| {
    if model.drawn {
        fail(model, "already drew")
    } else if List.is_empty(model.stock) {
        fail(model, "the stock is empty")
    } else {
        card = at(model.stock, 0)
        { ..model, hands: set_hand(model.hands, seat, List.append(hand_of(model, seat), card)), stock: List.drop_first(model.stock, 1), drawn: Bool.True, msg: "" }
    }
}

pass_turn : Model -> Model
pass_turn = |model| {
    empty = List.is_empty(model.stock)
    if !model.drawn and !empty {
        fail(model, "draw first")
    } else {
        count = if empty { model.passes + 1 } else { 0 }
        passed = { ..model, passes: count, msg: "" }
        if count >= model.seats {
            end_hand(passed, lowest_seat(passed), "blocked, won")
        } else {
            advance(passed)
        }
    }
}

play_card : Model, U64, Str, Str -> Model
play_card = |model, seat, card_word, suit_word| {
    card = parse_card(card_word)
    hand = hand_of(model, seat)
    named = suit_index(upper(suit_word))
    top = at(model.pile, List.len(model.pile) - 1)
    if card == none_card {
        fail(model, "unknown card '${echo_word(card_word)}' (try: play 7H, play 10H, play 8S D)")
    } else if !List.any(hand, |c| c == card) {
        fail(model, "not in your hand")
    } else if !playable(model, card) {
        fail(model, "does not match top ${card_name(top)} suit ${letter(suit_letters, model.suit)}")
    } else if rank_of(card) != 8 and suit_word != "" {
        fail(model, "only an eight names a suit (try: play ${card_name(card)})")
    } else if rank_of(card) == 8 and named == no_seat {
        fail(model, "name a suit for the eight (S H D C)")
    } else {
        next_suit = if rank_of(card) == 8 { named } else { suit_of(card) }
        left = List.keep_if(hand, |c| c != card)
        after = { ..model, hands: set_hand(model.hands, seat, left), pile: List.append(model.pile, card), suit: next_suit, passes: 0, msg: "" }
        if List.is_empty(left) { end_hand(after, seat, "won") } else { advance(after) }
    }
}

## The hand ends: `winner` takes the value of every other hand, and the
## journal reveals the deck and checks it against the commitment.
end_hand : Model, U64, Str -> Model
end_hand = |model, winner, how| {
    points = List.fold(seat_list(model.seats), 0, |acc, s| if s == winner { acc } else { acc + hand_value(hand_of(model, s)) })
    scores = RocList.replace_at(model.scores, winner, at(model.scores, winner) + points)
    seat_text = (winner + 1).to_str()
    hand_text = model.hand_no.to_str()
    result = "hand ${hand_text} ${how} by seat ${seat_text} for ${points.to_str()} points"
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "bad" }
    revealed = push_journal(push_journal(model.journal, result), "hand ${hand_text} reveal ${names(model.deck)} check ${check}")
    over = at(scores, winner) >= model.target
    journal = if over { push_journal(revealed, "match won by seat ${seat_text}") } else { revealed }
    phase = if over { "over" } else { "hand_over" }
    { ..model, scores: scores, journal: journal, phase: phase, result: result, msg: "" }
}

advance : Model -> Model
advance = |model| { ..model, turn: (model.turn + 1) % model.seats, drawn: Bool.False }

fail : Model, Str -> Model
fail = |model, text| { ..model, msg: "ERROR: ${text}" }

## The seat the human plays in solo mode: the viewer's seat, or seat 1
## for a spectator.
human_seat : Model -> U64
human_seat = |model| {
    seat = seat_index(model, model.viewer)
    if seat == no_seat { 0 } else { seat }
}

## The card the computer (or a hint) plays from `seat`: the most valuable
## legal card that is not an eight, else an eight; none_card when the seat
## has no legal card. Only that seat's own hand is read.
best_card : Model, U64 -> U64
best_card = |model, seat| {
    options = legal(model, seat)
    plain = List.keep_if(options, |c| rank_of(c) != 8)
    pool = if List.is_empty(plain) { options } else { plain }
    List.fold(pool, none_card, |acc, c| if acc == none_card or card_value(c) > card_value(acc) { c } else { acc })
}

## The suit an eight names: the most common suit in the hand that remains
## (the lowest suit on a tie).
named_suit : List(U64) -> U64
named_suit = |hand| {
    best = List.fold(
        [0, 1, 2, 3],
        { suit: 0, count: 0 },
        |acc, s| {
            count = List.len(List.keep_if(hand, |c| suit_of(c) == s))
            if count > acc.count { { suit: s, count: count } } else { acc }
        },
    )
    best.suit
}

## A suggestion for the viewer's seat, from its own hand only.
hint : Model -> Model
hint = |model| {
    seat = seat_index(model, model.viewer)
    if model.phase != "play" {
        fail(model, over_text(model))
    } else if seat == no_seat {
        fail(model, "a spectator has no hint")
    } else if seat != model.turn {
        fail(model, "not your turn")
    } else if Str.starts_with(model.msg, "HINT") {
        model
    } else if model.hints >= max_hints {
        fail(model, "no hints left (${max_hints.to_str()} per match; help lists the commands)")
    } else {
        card = best_card(model, seat)
        left_text = " (${(max_hints - model.hints - 1).to_str()} left)"
        suggestion = if card != none_card {
            left = List.keep_if(hand_of(model, seat), |c| c != card)
            named = if rank_of(card) == 8 { " ${letter(suit_letters, named_suit(left))}" } else { "" }
            "HINT play ${card_name(card)}${named}${left_text}"
        } else if !model.drawn and !List.is_empty(model.stock) {
            "HINT draw${left_text}"
        } else {
            "HINT pass${left_text}"
        }
        { ..model, hints: model.hints + 1, msg: suggestion }
    }
}

hints_left : Model -> U64
hints_left = |model| if model.hints >= max_hints { 0 } else { max_hints - model.hints }

## Solo play: while the computer holds the turn, it acts (drawing first
## when it must), until the human is to act or the hand ends. The fuel
## bound is far beyond the steps a hand can take.
cpu_loop : Model -> Model
cpu_loop = |model| cpu_steps(model, 200)

cpu_steps : Model, U64 -> Model
cpu_steps = |model, fuel|
    if !model.cpu or model.phase != "play" or model.turn == human_seat(model) or fuel == 0 {
        model
    } else {
        cpu_steps(cpu_step(model), fuel - 1)
    }

## One computer action for the seat on turn: its best card, a draw when
## it has no play, or a pass once it has drawn or the stock is empty.
cpu_step : Model -> Model
cpu_step = |model| {
    seat = model.turn
    card = best_card(model, seat)
    if card != none_card {
        left = List.keep_if(hand_of(model, seat), |c| c != card)
        next_suit = if rank_of(card) == 8 { named_suit(left) } else { suit_of(card) }
        after = { ..model, hands: set_hand(model.hands, seat, left), pile: List.append(model.pile, card), suit: next_suit, passes: 0, msg: "" }
        if List.is_empty(left) { end_hand(after, seat, "won") } else { advance(after) }
    } else if !model.drawn and !List.is_empty(model.stock) {
        drawn_card = at(model.stock, 0)
        { ..model, hands: set_hand(model.hands, seat, List.append(hand_of(model, seat), drawn_card)), stock: List.drop_first(model.stock, 1), drawn: Bool.True, msg: "" }
    } else {
        empty = List.is_empty(model.stock)
        count = if empty { model.passes + 1 } else { 0 }
        passed = { ..model, passes: count, msg: "" }
        if count >= model.seats { end_hand(passed, lowest_seat(passed), "blocked, won") } else { advance(passed) }
    }
}

## The cards `seat` may play now.
legal : Model, U64 -> List(U64)
legal = |model, seat| List.keep_if(hand_of(model, seat), |c| playable(model, c))

playable : Model, U64 -> Bool
playable = |model, card| {
    top = at(model.pile, List.len(model.pile) - 1)
    rank_of(card) == 8 or suit_of(card) == model.suit or rank_of(card) == rank_of(top)
}

## The seat holding the least value; the lowest seat on a tie.
lowest_seat : Model -> U64
lowest_seat = |model| {
    best = List.fold(
        seat_list(model.seats),
        { seat: 0, value: 999999 },
        |acc, s| {
            worth = hand_value(hand_of(model, s))
            if worth < acc.value { { seat: s, value: worth } } else { acc }
        },
    )
    best.seat
}

## The first seat with the highest score.
leader : Model -> U64
leader = |model| {
    best = List.fold(
        seat_list(model.seats),
        { seat: 0, score: 0 },
        |acc, s| {
            got = at(model.scores, s)
            if got > acc.score { { seat: s, score: got } } else { acc }
        },
    )
    best.seat
}

hand_value : List(U64) -> U64
hand_value = |cards| List.fold(cards, 0, |acc, c| acc + card_value(c))

card_value : U64 -> U64
card_value = |card| {
    r = rank_of(card)
    if r == 8 {
        50
    } else if r >= 11 {
        10
    } else {
        r
    }
}

push_journal : List(Str), Str -> List(Str)
push_journal = |journal, entry| {
    longer = List.append(journal, entry)
    size = List.len(longer)
    if size > max_journal { List.drop_first(longer, size - max_journal) } else { longer }
}

seat_list : U64 -> List(U64)
seat_list = |count| List.map_with_index(List.repeat("", count), |_z, i| i)

## Seat "1"-"4" (within the match) as 0-3; no_seat otherwise.
seat_index : Model, Str -> U64
seat_index = |model, word| {
    n = at_digit(word)
    if List.len(Str.to_utf8(word)) == 1 and n >= 1 and n <= model.seats { n - 1 } else { no_seat }
}

## A one-digit word's value; 99 when it is not one digit.
at_digit : Str -> U64
at_digit = |word| {
    bytes = Str.to_utf8(word)
    if List.len(bytes) == 1 { digit_at(bytes, 0) } else { 99 }
}

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat|
    match List.get(model.hands, seat) {
        Ok(cards) => cards
        Err(_) => []
    }

set_hand : List(List(U64)), U64, List(U64) -> List(List(U64))
set_hand = |hands, seat, cards|
    match List.set(hands, seat, cards) {
        Ok(updated) => updated
        Err(_) => hands
    }

suit_of : U64 -> U64
suit_of = |card| card / 13

rank_of : U64 -> U64
rank_of = |card| card % 13 + 1

card_name : U64 -> Str
card_name = |card| "${letter(rank_letters, card % 13)}${letter(suit_letters, card / 13)}"

names : List(U64) -> Str
names = |cards| Str.join_with(List.map(cards, card_name), " ")

letter : List(Str), U64 -> Str
letter = |options, index|
    match List.get(options, index) {
        Ok(text) => text
        Err(_) => "?"
    }

## Index of `word` in `options`; no_seat when absent.
index_of : List(Str), Str -> U64
index_of = |options, word| {
    found = List.fold_with_index(options, no_seat, |acc, w, i| if acc == no_seat and w == word { i } else { acc })
    found
}

## A suit letter or word in any case ("D", "diamonds"); no_seat otherwise.
suit_index : Str -> U64
suit_index = |word| {
    named = upper(word)
    if named == "S" or named == "SPADE" or named == "SPADES" {
        0
    } else if named == "H" or named == "HEART" or named == "HEARTS" {
        1
    } else if named == "D" or named == "DIAMOND" or named == "DIAMONDS" {
        2
    } else if named == "C" or named == "CLUB" or named == "CLUBS" {
        3
    } else {
        no_seat
    }
}

## A card written as rank then suit ("7H", "TD", "10d", "qs"); none_card
## when it is not one.
parse_card : Str -> U64
parse_card = |word| {
    bytes = Str.to_utf8(upper(word))
    short = if List.len(bytes) == 3 and at_byte(bytes, 0) == 49 and at_byte(bytes, 1) == 48 { List.concat([84], List.drop_first(bytes, 2)) } else { bytes }
    r = index_of(rank_letters, RocText.text_of(List.take_first(short, 1)))
    s = index_of(suit_letters, RocText.text_of(List.drop_first(short, 1)))
    if List.len(short) == 2 and r != no_seat and s != no_seat { s * 13 + r } else { none_card }
}

at_byte : List(U8), U64 -> U8
at_byte = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b
        Err(_) => 0
    }

upper : Str -> Str
upper = |word| RocText.text_of(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

lower : Str -> Str
lower = |word| RocText.text_of(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

part : List(Str), U64 -> Str
part = |words, index|
    match List.get(words, index) {
        Ok(text) => text
        Err(_) => ""
    }

## The table as one viewer sees it: its own hand, every other hand and the
## stock as counts.
view : Model -> Str
view = |model| {
    mine = view_seat(model)
    projected = if mine == no_seat { HiddenView.concealed(model.hands) } else { HiddenView.own_only(mine, model.hands) }
    head = "EIGHTS seats=${model.seats.to_str()} hand=${model.hand_no.to_str()} phase=${model.phase} turn=${(model.turn + 1).to_str()} viewer=${model.viewer}"
    top = at(model.pile, List.len(model.pile) - 1)
    table = "top ${card_name(top)} suit ${letter(suit_letters, model.suit)} stock ${List.len(model.stock).to_str()}"
    lead = leader(model)
    cpu_text = if model.cpu { "on" } else { "off" }
    goal = "GOAL first to ${model.target.to_str()}; leader seat ${(lead + 1).to_str()} score ${at(model.scores, lead).to_str()}; cpu ${cpu_text}; hints ${hints_left(model).to_str()} left"
    rows = List.map(seat_list(model.seats), |s| seat_line(model, s, List.get(projected, s) ?? Redacted(0)))
    danger = if model.phase == "play" {
        one_card = List.map(List.keep_if(seat_list(model.seats), |s| s != mine and List.len(hand_of(model, s)) == 1), |s| "DANGER seat ${(s + 1).to_str()} has one card")
        lead_score = at(model.scores, lead)
        close = if lead != mine and lead_score < model.target and lead_score + 25 >= model.target {
            ["DANGER seat ${(lead + 1).to_str()} is ${(model.target - lead_score).to_str()} from the target"]
        } else {
            []
        }
        List.concat(one_card, close)
    } else {
        []
    }
    buttons = "Buttons: ${Str.join_with(List.map(button_labels(model), |label| "[${label}]"), " ")}"
    options = legal(model, mine)
    can_draw = !model.drawn and !List.is_empty(model.stock)
    action = if can_draw { "draw" } else { "pass" }
    turn_lines = if model.phase == "play" and mine != no_seat and mine == model.turn {
        parts = List.concat(List.map(options, |card| play_label(model, mine, card)), [action])
        ["your turn: ${Str.join_with(parts, " | ")}"]
    } else if model.phase == "over" {
        [model.result, "match won by seat ${(leader(model) + 1).to_str()}", grade_text(model), "rematch deals a new match, first to ${rematch_target(model).to_str()}"]
    } else if model.phase == "hand_over" {
        [model.result, "next deals hand ${(model.hand_no + 1).to_str()}"]
    } else {
        []
    }
    note = if model.msg == "" { [] } else { [model.msg] }
    Str.join_with(List.concat(List.concat([head, goal, table, "commit ${model.commit}"], rows), List.concat(danger, List.concat(turn_lines, List.append(note, buttons)))), "\n")
}

## One legal play as a complete command, an eight carrying the suit it
## would name, so the label works exactly as typed.
play_label : Model, U64, U64 -> Str
play_label = |model, seat, card| {
    named = if rank_of(card) == 8 {
        left = List.keep_if(hand_of(model, seat), |c| c != card)
        " ${letter(suit_letters, named_suit(left))}"
    } else {
        ""
    }
    "play ${card_name(card)}${named}"
}

## The state-aware button row: only commands that would succeed right
## now, each label a complete command. On the viewer's turn that is its
## legal plays plus draw-or-pass and a hint while any remain; off turn
## (hotseat) it is the seat switches; a finished hand offers next and a
## finished match rematch. Cpu, help and reset always work.
button_labels : Model -> List(Str)
button_labels = |model| {
    mine = view_seat(model)
    tail = ["cpu", "help", "reset"]
    if model.phase == "hand_over" {
        List.concat(["next"], tail)
    } else if model.phase == "over" {
        List.concat(["rematch"], tail)
    } else if mine != no_seat and mine == model.turn {
        plays = List.map(legal(model, mine), |card| play_label(model, mine, card))
        action = if !model.drawn and !List.is_empty(model.stock) { "draw" } else { "pass" }
        hint_part = if hints_left(model) > 0 { ["hint"] } else { [] }
        List.concat(List.concat(plays, [action]), List.concat(hint_part, tail))
    } else {
        switches = if model.cpu {
            []
        } else {
            seats = List.map(List.keep_if(seat_list(model.seats), |s| s != mine), |s| "as ${(s + 1).to_str()}")
            if model.viewer == "spectator" { seats } else { List.append(seats, "as spectator") }
        }
        List.concat(switches, tail)
    }
}

## The viewer's grade for a finished match (the winner's, for a
## spectator): margin and hints spent decide a win's letter, closeness
## a loss's.
grade_letter : Model -> Str
grade_letter = |model| {
    winner = leader(model)
    mine = seat_index(model, model.viewer)
    graded = if mine == no_seat { winner } else { mine }
    runner = List.fold(seat_list(model.seats), 0, |acc, s| if s == winner or at(model.scores, s) <= acc { acc } else { at(model.scores, s) })
    margin = at(model.scores, winner) - runner
    if graded == winner {
        if model.hints == 0 and margin >= 50 {
            "S"
        } else if margin >= 30 and model.hints <= 1 {
            "A"
        } else if margin >= 15 {
            "B"
        } else if margin >= 5 {
            "C"
        } else {
            "D"
        }
    } else if margin <= 5 {
        "C"
    } else if margin <= 15 {
        "D"
    } else {
        "F"
    }
}

grade_text : Model -> Str
grade_text = |model| {
    winner = leader(model)
    mine = seat_index(model, model.viewer)
    graded = if mine == no_seat { winner } else { mine }
    runner = List.fold(seat_list(model.seats), 0, |acc, s| if s == winner or at(model.scores, s) <= acc { acc } else { at(model.scores, s) })
    margin = (at(model.scores, winner) - runner).to_str()
    outcome = if graded == winner { "won by ${margin}" } else { "seat ${(winner + 1).to_str()} won by ${margin}" }
    "GRADE seat ${(graded + 1).to_str()} ${grade_letter(model)} (${outcome}, hints used ${model.hints.to_str()})"
}

## Invalid or incomplete seat shapes cannot expose a private hand or legal
## card labels. This is a pure view boundary, not host authentication.
view_seat : Model -> U64
view_seat = |model|
    if model.seats >= 2 and model.seats <= 4 and List.len(model.hands) == model.seats {
        seat_index(model, model.viewer)
    } else {
        no_seat
    }

seat_line : Model, U64, HiddenView.Hand(U64) -> Str
seat_line = |model, s, hand| {
    cards = HiddenView.visible_cards(hand)
    shown = if !List.is_empty(cards) { " hand ${names(cards)}" } else { "" }
    "seat ${(s + 1).to_str()} cards ${HiddenView.hand_len(hand).to_str()} score ${at(model.scores, s).to_str()}${shown}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## Counts only: no hand and no stock card appears here. The reveal entries
## of the journal name the deck only once its hand is over.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"scores\":[", d, "")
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
    top = at(model.pile, List.len(model.pile) - 1)
    winner = (leader(model) + 1).to_str()
    outcome = if model.phase == "over" { winner } else { "in_progress" }
    summary = if model.phase == "over" {
        "Seat ${winner} wins with ${at(model.scores, leader(model)).to_str()} points"
    } else {
        "In progress (hand ${model.hand_no.to_str()})"
    }
    number = |n| RocJson.Number(n.to_str())
    encode_or_crash(
        RocJson.Object([
            { key: "seats", value: number(model.seats) },
            { key: "hand", value: number(model.hand_no) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "turn", value: number(model.turn + 1) },
            { key: "top", value: RocJson.String(card_name(top)) },
            { key: "suit", value: RocJson.String(letter(suit_letters, model.suit)) },
            { key: "stock", value: number(List.len(model.stock)) },
            { key: "cards", value: RocJson.Array(List.map(model.hands, |h| number(List.len(h)))) },
            { key: "scores", value: RocJson.Array(List.map(model.scores, number)) },
            { key: "cpu", value: RocJson.Bool(model.cpu) },
            { key: "hints_left", value: number(hints_left(model)) },
            { key: "grade", value: RocJson.String(if model.phase == "over" { grade_letter(model) } else { "" }) },
            { key: "leader", value: number(leader(model) + 1) },
            { key: "target", value: number(model.target) },
            { key: "commit", value: RocJson.String(model.commit) },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "journal", value: RocJson.from_strings(model.journal) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("eights") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array(List.map(seat_list(model.seats), |s| RocJson.String((s + 1).to_str()))) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is "e8", then the seed, seats, target, hand, turn, whether the
## seat on turn has drawn (0 or 1), the passes in a row, the suit to follow,
## the phase, the viewer and the scores (comma-separated), then the deck,
## the stock, the pile and each hand as two-digit cards, then the journal
## (entries split by ";"), the last hand's result, the message, whether
## solo cpu play is on (0 or 1) and the hints used, all split by "|". It
## is the one place that holds the hidden cards.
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
id_raw_snapshot = |model| {
    drawn = if model.drawn { "1" } else { "0" }
    fields = [
        "e8",
        model.seed.to_str(),
        model.seats.to_str(),
        model.target.to_str(),
        model.hand_no.to_str(),
        model.turn.to_str(),
        drawn,
        model.passes.to_str(),
        model.suit.to_str(),
        model.phase,
        model.viewer,
        Str.join_with(List.map(model.scores, |n| n.to_str()), ","),
        cards_text(model.deck),
        cards_text(model.stock),
        cards_text(model.pile),
    ]
    cpu_text = if model.cpu { "1" } else { "0" }
    # A "|" inside the status line would split the field, so it travels as "¦" (#32066).
    tail = [Str.join_with(model.journal, ";"), model.result, Str.join_with(Str.split_on(model.msg, "|"), "¦"), cpu_text, model.hints.to_str()]
    Str.join_with(List.concat(List.concat(fields, List.map(model.hands, cards_text)), tail), "|")
}

cards_text : List(U64) -> Str
cards_text = |cards| List.fold(cards, "", |acc, card| "${acc}${RocText.zero_pad(card, 2)}")

## A snapshot is only taken back if play could leave it: two to four seats,
## the deck the seed and hand number actually shuffle to, every card once
## across the stock, the pile and the hands, a card on the pile with the
## suit to follow matching it (unless it is an eight), a target a match or
## rematch could set, a phase the hands and passes agree with (a blocked
## hand ends with every seat having passed), a known viewer, a winner only
## once a score reaches the target, and message, result and journal text
## of the shapes play writes (no injected lines). Legacy snapshots without
## the trailing hints field restore with no hints used, and without the
## cpu field too, with solo play off. Anything else restores a new match.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    fields = Str.split_on(text, "|")
    seats = whole(part(fields, 2))
    count = if seats >= 2 and seats <= 4 { seats } else { 0 }
    piles = List.map(List.sublist(fields, { start: 12, len: 3 + count }), |t| parse_cards(Str.to_utf8(t)))
    numbers = List.map([1, 3, 4, 5, 7, 8], |i| whole(part(fields, i)))
    seed = whole(part(fields, 1))
    target = whole(part(fields, 3))
    hand_no = whole(part(fields, 4))
    turn = whole(part(fields, 5))
    passes = whole(part(fields, 7))
    suit = whole(part(fields, 8))
    phase = part(fields, 9)
    viewer = part(fields, 10)
    scores = List.map(Str.split_on(part(fields, 11), ","), whole)
    deck = pile_at(piles, 0)
    stock = pile_at(piles, 1)
    pile = pile_at(piles, 2)
    hands = List.drop_first(piles, 3)
    cpu_field = part(fields, 18 + count)
    hints = if List.len(fields) == 20 + count { whole(part(fields, 19 + count)) } else { 0 }
    journal_text = part(fields, 15 + count)
    journal = if journal_text == "" { [] } else { Str.split_on(journal_text, ";") }
    msg = Str.join_with(Str.split_on(part(fields, 17 + count), "¦"), "|")
    result = part(fields, 16 + count)
    candidate = {
        seed: seed,
        seats: count,
        target: target,
        hand_no: hand_no,
        deck: deck,
        commit: commitment(hand_no, deck),
        hands: hands,
        stock: stock,
        pile: pile,
        suit: suit,
        turn: turn,
        drawn: part(fields, 6) == "1",
        passes: passes,
        phase: phase,
        scores: scores,
        viewer: if cpu_field == "1" and viewer == "spectator" { "1" } else { viewer },
        cpu: cpu_field == "1",
        hints: hints,
        journal: journal,
        result: result,
        msg: msg,
        difficulty: "normal",
    }
    cpu_ok = cpu_field == "0" or cpu_field == "1"
    shape_ok = part(fields, 0) == "e8" and count != 0 and (List.len(fields) == 18 + count or (List.len(fields) == 19 + count and cpu_ok) or (List.len(fields) == 20 + count and cpu_ok and hints <= max_hints))
    numbers_ok = List.all(numbers, |n| n != unparsed) and List.all(scores, |n| n != unparsed and n <= 1000) and List.len(scores) == count
    drawn_ok = part(fields, 6) == "0" or part(fields, 6) == "1"
    target_ok = target == 100 or target == 150 or target == 200 or target == 250 or target == 300
    ranges_ok = target_ok and hand_no >= 1 and hand_no <= 1000000 and turn < count and passes <= count and suit < 4
    piles_ok = List.all(List.sublist(fields, { start: 12, len: 3 + count }), |t| pile_ok(Str.to_utf8(t)))
    every = List.concat(List.concat(stock, pile), List.fold(hands, [], |acc, h| List.concat(acc, h)))
    cards_ok = is_full(deck) and deck == shuffle(seed, hand_no) and is_full(every) and !List.is_empty(pile)
    top = if List.is_empty(pile) { none_card } else { at(pile, List.len(pile) - 1) }
    suit_ok = List.is_empty(pile) or rank_of(top) == 8 or suit == suit_of(top)
    phase_ok = phase == "play" or phase == "hand_over" or phase == "over"
    empty_hand = List.any(hands, |h| List.is_empty(h))
    blocked_state = List.is_empty(stock) and passes == count
    play_state_ok = phase != "play" or (!empty_hand and passes < count and (passes == 0 or List.is_empty(stock)))
    end_state_ok = phase == "play" or empty_hand or blocked_state
    viewer_ok = viewer == "spectator" or seat_index(candidate, viewer) != no_seat
    top_score = List.fold(scores, 0, |acc, n| if n > acc { n } else { acc })
    score_ok = if phase == "over" { top_score >= target } else { top_score < target }
    journal_ok = List.len(journal) <= max_journal and List.all(journal, |entry| List.len(Str.to_utf8(entry)) <= 300 and !Str.contains(entry, "\n"))
    msg_ok = List.len(Str.to_utf8(msg)) <= 200 and !Str.contains(msg, "\n") and (msg == "" or Str.starts_with(msg, "ERROR:") or Str.starts_with(msg, "HINT") or Str.starts_with(msg, "HELP") or Str.starts_with(msg, "NOTICE"))
    result_ok = List.len(Str.to_utf8(result)) <= 200 and !Str.contains(result, "\n") and (result == "" or Str.starts_with(result, "hand "))
    if shape_ok and numbers_ok and drawn_ok and ranges_ok and piles_ok and cards_ok and suit_ok and phase_ok and play_state_ok and end_state_ok and viewer_ok and score_ok and journal_ok and msg_ok and result_ok {
        cpu_loop(candidate)
    } else {
        init(0)
    }
}
## A number that did not parse.
unparsed : U64
unparsed = 18446744073709551615

whole : Str -> U64
whole = |word| {
    digits_only = List.all(Str.to_utf8(word), |b| b >= 48 and b <= 57) and word != ""
    parsed = match U64.from_str(word) {
        Ok(n) => n
        Err(_) => unparsed
    }
    if digits_only { parsed } else { unparsed }
}

is_full : List(U64) -> Bool
is_full = |cards| List.len(cards) == 52 and List.all(fresh_deck, |card| List.any(cards, |c| c == card))

pile_at : List(List(U64)), U64 -> List(U64)
pile_at = |piles, index|
    match List.get(piles, index) {
        Ok(cards) => cards
        Err(_) => []
    }

parse_cards : List(U8) -> List(U64)
parse_cards = |bytes| List.map_with_index(List.repeat("", List.len(bytes) / 2), |_z, i| number_at(bytes, 2 * i, 2))

pile_ok : List(U8) -> Bool
pile_ok = |bytes| List.len(bytes) % 2 == 0 and List.all(bytes, |b| b >= 48 and b <= 57) and List.all(parse_cards(bytes), |card| card < 52)


# --- SHA-256 ---------------------------------------------------------------

mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.


# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "eights attempted to encode an invalid or oversized JSON value"
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 { d.to_u64() - 48 } else { 99 }
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `count` digits.


at : List(U64), U64 -> U64
at = |counts, index|
    match List.get(counts, index) {
        Ok(n) => n
        Err(_) => 0
    }

swap_at : List(U64), U64, U64 -> List(U64)
swap_at = |cards, i, j| {
    a = at(cards, i)
    b = at(cards, j)
    RocList.replace_at(RocList.replace_at(cards, i, b), j, a)
}

# --- Tests ---------------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

## The greedy match for seed 119: as many of its 238 inputs as asked.
match_inputs : List(Str)
match_inputs = ["as 1", "play 8H H", "as 2", "play 5H", "as 1", "play JH", "as 2", "play 9H", "as 1", "play AH", "as 2", "play AS", "as 1", "play AD", "as 2", "draw", "as 2", "pass", "as 1", "play KD", "as 2", "draw", "as 2", "pass", "as 1", "play KC", "as 2", "play TC", "as 1", "play 9C", "next", "as 2", "play 3H", "as 1", "play 2H", "as 2", "play 2C", "as 1", "play KC", "as 2", "play QC", "as 1", "play 4C", "as 2", "play 4S", "as 1", "play 4H", "as 2", "play 8S D", "as 1", "play 6D", "as 2", "play JD", "as 1", "draw", "as 1", "play 3D", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play 5D", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play 9D", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play AD", "as 1", "play AS", "as 2", "play 2S", "as 1", "play JS", "as 2", "play 6S", "as 1", "play QS", "as 2", "play 3S", "as 1", "draw", "as 1", "play TS", "as 2", "draw", "as 2", "pass", "as 1", "play TH", "as 2", "play 7H", "as 1", "play KH", "as 2", "draw", "as 2", "pass", "as 1", "play AH", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "play AC", "as 2", "play 6C", "as 1", "play JC", "next", "as 1", "play AD", "as 2", "play 8H S", "as 1", "play KS", "as 2", "play 6S", "as 1", "play QS", "as 2", "play QH", "as 1", "play QC", "as 2", "play JC", "as 1", "play 4C", "as 2", "draw", "as 2", "play 4D", "as 1", "play 8S C", "as 2", "draw", "as 2", "pass", "as 1", "play TC", "next", "as 2", "play 2H", "as 1", "play 2C", "as 2", "play 3C", "as 1", "play JC", "as 2", "play JH", "as 1", "play JS", "as 2", "play TS", "as 1", "play TH", "as 2", "play 5H", "as 1", "draw", "as 1", "pass", "as 2", "play 5C", "as 1", "play 7C", "as 2", "play QC", "next", "as 1", "play 8D C", "as 2", "play 5C", "as 1", "play 2C", "as 2", "draw", "as 2", "pass", "as 1", "play QC", "as 2", "play QS", "as 1", "play QD", "as 2", "play 7D", "as 1", "play 8S C", "as 2", "draw", "as 2", "pass", "as 1", "play JC", "as 2", "draw", "as 2", "pass", "as 1", "play 4C"]

played : U64 -> Model
played = |n| run(119, List.take_first(match_inputs, n))

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_bytes([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect List.all(fresh_deck, |c| parse_card(card_name(c)) == c)
expect parse_card("10h") == parse_card("TH") and parse_card("qs") == 11 and parse_card("1H") == none_card and parse_card("") == none_card

# The deal: seven cards a seat for two, the viewer's own hand only, and the commitment.
expect view(init(7)) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect snapshot(init(7)) == "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d|||0|0"
expect {
    m0 = init(0)
    m0.commit == commitment(m0.hand_no, m0.deck)
        and Str.starts_with(m0.commit, "a19624a4b5c54aa7d328aff63e862dde")
        and view(m0) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3S suit S stock 37\ncommit ${m0.commit}\nseat 1 cards 7 score 0 hand KC TC 7C AH 4S AD 9C\nseat 2 cards 7 score 0\nyour turn: play 4S | draw\nButtons: [play 4S] [draw] [hint] [cpu] [help] [reset]"
}
expect view(run(7, ["as 2"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=2\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S\nButtons: [as 1] [as spectator] [cpu] [help] [reset]"
expect view(run(7, ["as spectator"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=spectator\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0\nButtons: [as 1] [as 2] [cpu] [help] [reset]"
expect view(run(7, ["new 3"])) == "EIGHTS seats=3 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop KC suit C stock 36\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 5 score 0 hand 5D 2D KS 6D 7H\nseat 2 cards 5 score 0\nseat 3 cards 5 score 0\nyour turn: play KS | draw\nNOTICE new match: 3 seats, first to 100\nButtons: [play KS] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["new 4"])) == "EIGHTS seats=4 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 7D suit D stock 31\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 5 score 0 hand 5D 8S 4S 7H KD\nseat 2 cards 5 score 0\nseat 3 cards 5 score 0\nseat 4 cards 5 score 0\nyour turn: play 5D | play 8S D | play 7H | play KD | draw\nNOTICE new match: 4 seats, first to 100\nButtons: [play 5D] [play 8S D] [play 7H] [play KD] [draw] [hint] [cpu] [help] [reset]"

# Errors leave the table as it was and say why.
expect view(run(7, ["as 2", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=2\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S\nERROR: not your turn\nButtons: [as 1] [as spectator] [cpu] [help] [reset]"
expect view(run(7, ["as spectator", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=spectator\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0\nERROR: a spectator cannot play\nButtons: [as 1] [as 2] [cpu] [help] [reset]"
expect view(run(7, ["as 5"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: unknown seat '5' (try: as 1 or as spectator)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["as 3"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: unknown seat '3' (try: as 1 or as spectator)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["new 5"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: seats must be 2 to 4 (try: new 3)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["next"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: the hand is not over (next deals after a hand; rematch after the match)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["dance"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: unknown command 'dance' (try: help)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play ZZ"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: unknown card 'ZZ' (try: play 7H, play 10H, play 8S D)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: play needs a card (try: play 7H or play 8S D)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["draw", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 36\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | pass\nERROR: already drew\nButtons: [play 5D] [play 8S S] [pass] [hint] [cpu] [help] [reset]"
expect view(run(7, ["pass"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: draw first\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play AS"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: not in your hand\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play QH"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: does not match top 3D suit D\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play 8S"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: name a suit for the eight (S H D C)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect view(run(7, ["play 8S X"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | draw\nERROR: name a suit for the eight (S H D C)\nButtons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]"
expect Str.starts_with(run(7, [""]).msg, "ERROR: type a command") and run(7, [""]).stock == init(7).stock and run(7, ["   "]).turn == 0

# Plays: a matching card, an eight that names a suit, and a draw then pass.
expect view(run(7, ["play 5D"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 5D suit D stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 6 score 0 hand QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nButtons: [as 2] [as spectator] [cpu] [help] [reset]"
expect view(run(7, ["play 8S c"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 8S suit C stock 37\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 6 score 0 hand 5D QH KS 4S TC 7H\nseat 2 cards 7 score 0\nButtons: [as 2] [as spectator] [cpu] [help] [reset]"
expect view(run(7, ["draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 36\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0\nyour turn: play 5D | play 8S S | pass\nButtons: [play 5D] [play 8S S] [pass] [hint] [cpu] [help] [reset]"
expect view(run(7, ["draw", "pass"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 36\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0\nButtons: [as 2] [as spectator] [cpu] [help] [reset]"
expect view(run(7, ["draw", "pass", "as 2"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=2\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 36\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 8 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S\nyour turn: play 2D | play 6D | play 4D | draw\nButtons: [play 2D] [play 6D] [play 4D] [draw] [hint] [cpu] [help] [reset]"
expect run(7, ["PLAY 5d"]) == run(7, ["play 5D"])

# The whole seed-119 match, hand by hand, to a winner.
expect view(played(30)) == "EIGHTS seats=2 hand=1 phase=hand_over turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 32; cpu off; hints 3 left\ntop 9C suit C stock 35\ncommit cc1c3fbe3c6af3926c5a355ca78bb822839fedd3924591cff366d6f2423dca02\nseat 1 cards 0 score 32\nseat 2 cards 5 score 0\nhand 1 won by seat 1 for 32 points\nnext deals hand 2\nButtons: [next] [cpu] [help] [reset]"
expect view(played(145)) == "EIGHTS seats=2 hand=2 phase=hand_over turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 45; cpu off; hints 3 left\ntop JC suit C stock 20\ncommit 28631afd1652189f40fa901e948c882ab01c96d2798557f043fdec5250b0bdd8\nseat 1 cards 0 score 45\nseat 2 cards 2 score 0\nhand 2 won by seat 1 for 13 points\nnext deals hand 3\nButtons: [next] [cpu] [help] [reset]"
expect view(played(176)) == "EIGHTS seats=2 hand=3 phase=hand_over turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 71; cpu off; hints 3 left\ntop TC suit C stock 35\ncommit b657376878720a40502dea0de3e8cf7b22e793a8f7cbe4238b4e740854a268a4\nseat 1 cards 0 score 71\nseat 2 cards 4 score 0\nhand 3 won by seat 1 for 26 points\nnext deals hand 4\nButtons: [next] [cpu] [help] [reset]"
expect view(played(205)) == "EIGHTS seats=2 hand=4 phase=hand_over turn=2 viewer=2\nGOAL first to 100; leader seat 1 score 71; cpu off; hints 3 left\ntop QC suit C stock 36\ncommit 3d68d4a54bd8e4c0a089c0bb70c1c7007c4f17c72e6dd1964e75c4b2d66b9293\nseat 1 cards 3 score 71\nseat 2 cards 0 score 15\nhand 4 won by seat 2 for 15 points\nnext deals hand 5\nButtons: [next] [cpu] [help] [reset]"
expect view(played(238)) == "EIGHTS seats=2 hand=5 phase=over turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 116; cpu off; hints 3 left\ntop 4C suit C stock 34\ncommit 917f8f4a97dc83530fd63406a16f88e9d08f87dc5dbfd38e079cff5497119d56\nseat 1 cards 0 score 116\nseat 2 cards 7 score 15\nhand 5 won by seat 1 for 45 points\nmatch won by seat 1\nGRADE seat 1 S (won by 101, hints used 0)\nrematch deals a new match, first to 150\nButtons: [rematch] [cpu] [help] [reset]"
expect view(update(played(238), 1, "play AS")) == "EIGHTS seats=2 hand=5 phase=over turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 116; cpu off; hints 3 left\ntop 4C suit C stock 34\ncommit 917f8f4a97dc83530fd63406a16f88e9d08f87dc5dbfd38e079cff5497119d56\nseat 1 cards 0 score 116\nseat 2 cards 7 score 15\nhand 5 won by seat 1 for 45 points\nmatch won by seat 1\nGRADE seat 1 S (won by 101, hints used 0)\nrematch deals a new match, first to 150\nERROR: the match is over (rematch or reset)\nButtons: [rematch] [cpu] [help] [reset]"
expect update(played(238), 1, "next").phase == "play" and update(played(238), 1, "next").target == 150 and update(played(238), 1, "next").hand_no == 1 and update(played(238), 1, "next").scores == [0, 0]
expect List.len(played(238).journal) == 16
expect List.all(played(238).journal, |j| !Str.contains(j, "check bad"))
expect { ..update(played(238), 1, "reset"), msg: "" } == init(119) and update(played(238), 1, "reset").msg == "NOTICE reset: 2 seats, first to 100"

# Records: counts and the summary, never a card in a hand or the stock.
expect Str.contains(records(played(238)), "\"outcome\":\"1\"") and Str.contains(records(played(238)), "\"summary\":\"Seat 1 wins with 116 points\"")
expect Str.contains(records(init(7)), "\"outcome\":\"in_progress\"") and Str.contains(records(init(7)), "\"summary\":\"In progress (hand 1)\"")
expect Str.contains(records(init(7)), "\"cards\":[7,7]") and Str.contains(records(init(7)), "\"app_id\":\"eights\"")
expect List.all(["KC", "KD", "2C", "3C", "JH", "7D", "JS", "9D", "6C", "7C", "JC", "JD", "KH", "QD", "8C", "AH", "TS", "8H", "AS", "5S", "2H", "3H", "9S", "AD", "6S", "2S", "5C", "9H", "TH", "QC", "8D", "TD", "3S", "4C", "QS", "6H", "9C", "5D", "QH", "8S", "KS", "4S", "TC", "7H", "4H", "2D", "5H", "AC", "6D", "4D", "7S"], |t| !Str.contains(records(init(7)), "\"${t}\"") and !Str.contains(records(init(7)), " ${t}"))

# A blocked hand: the stock is empty and every seat passes.
blocked : Model
blocked = restore("e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847||3841323445493625374613092000041415082605014321225033350242111847302407120348191627173931290628|5140|231044|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||")
expect view(blocked) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 0\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0\nyour turn: pass\nButtons: [pass] [hint] [cpu] [help] [reset]"
expect view(update(blocked, 1, "draw")) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 0\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0\nyour turn: pass\nERROR: the stock is empty\nButtons: [pass] [hint] [cpu] [help] [reset]"
expect view(update(blocked, 1, "pass")) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\nGOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left\ntop 3D suit D stock 0\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0\nButtons: [as 2] [as spectator] [cpu] [help] [reset]"
expect view(run_from(blocked, ["pass", "as 2", "pass"])) == "EIGHTS seats=2 hand=1 phase=hand_over turn=2 viewer=2\nGOAL first to 100; leader seat 1 score 26; cpu off; hints 3 left\ntop 3D suit D stock 0\ncommit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d\nseat 1 cards 2 score 26\nseat 2 cards 3 score 0 hand JH JS 6C\nhand 1 blocked, won by seat 1 for 26 points\nnext deals hand 2\nButtons: [next] [cpu] [help] [reset]"
expect {
    m2 = run_from(blocked, ["pass", "as 2", "pass", "next"])
    m2.commit == commitment(m2.hand_no, m2.deck)
        and Str.starts_with(m2.commit, "23989363a90639f34d80d72578c4d215")
        and view(m2) == "EIGHTS seats=2 hand=2 phase=play turn=2 viewer=2\nGOAL first to 100; leader seat 1 score 26; cpu off; hints 3 left\ntop 5H suit H stock 37\ncommit ${m2.commit}\nseat 1 cards 7 score 26\nseat 2 cards 7 score 0 hand 8D JC 2H 9H 7C 6D JS\nyour turn: play 8D H | play 2H | play 9H | draw\nButtons: [play 8D H] [play 2H] [play 9H] [draw] [hint] [cpu] [help] [reset]"
}

run_from : Model, List(Str) -> Model
run_from = |start, inputs| List.fold(inputs, start, |m, ev| update(m, 1, ev))

# Snapshots round-trip, a restored match plays on the same, and states play
# could not leave restore a new match.
expect List.all([0, 1, 2, 30, 30, 31, 150, 238], |n| restore(snapshot(played(n))) == played(n))
expect run_from(restore(snapshot(played(100))), List.drop_first(match_inputs, 100)) == played(238)
expect restore(snapshot(run(7, ["new 4", "as 3", "play ZZ"]))) == run(7, ["new 4", "as 3", "play ZZ"])
expect List.all(["", "nonsense", "e9|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|18446744073709551616|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|-1|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|5|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|3|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|0|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|0|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|2|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|2|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|2|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|4|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|won|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|3|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|0|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|100,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|over|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111830|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847||30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|285|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|3028|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d|", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d|||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111852|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit c0c725c5b425f3a8c87e23a0db0cbbe5e4ccb5f348384417c281e29e1aa0a06d||"], |s| restore(s) == init(0))
expect restore("e8|119|2|100|5|0|0|0|3|over|1|116,15|40135012492142083343371807112832293124380144164626350548413436300310141525193922174500022006040927472351|24380144164626350548413436300310141525193922174500022006040927472351|2833434050113732074942||13122108182931|hand 1 commit cc1c3fbe3c6af3926c5a355ca78bb822839fedd3924591cff366d6f2423dca02;hand 1 won by seat 1 for 32 points;hand 1 reveal JH TC KC 6S AD 5C AH AS 8H 4C KD 5H 9C 9H 7S JS 7H QC 2S 4H 4D QH 3D 6C 8S KH TS AC 3H JD TD JC 3S 8D 7C 9S 5D 2H 2C 9D 7D 2D QD TH 4S 5S KS 3C 8C 6D 6H QS check ok;hand 2 commit 28631afd1652189f40fa901e948c882ab01c96d2798557f043fdec5250b0bdd8;hand 2 won by seat 1 for 13 points;hand 2 reveal KC JD 2H 2C 4C 2S TH 4S KH 3H 6D QC 4H 8S 6H 3D 7H AS 5D JS 6S QS 3S JC 9D AH AD TS 4D 6C 9S AC 8H TC JH 7S QD 9C 9H 8C KS QH 5S 8D KD 7D 5H 3C 7C 2D TD 5C check ok;hand 3 commit b657376878720a40502dea0de3e8cf7b22e793a8f7cbe4238b4e740854a268a4;hand 3 won by seat 1 for 26 points;hand 3 reveal QC 8H 4C 6S AD TH KS 9D QS JC 8S 5D TC QH AH 4D 2D 3S 6H JD 5C AC 7H 2C 7C 3H 3D 4S 2S TD 2H KD 7S KC JS KH 5S 4H 9C 7D QD 8D 6C AS 8C 9S TS 3C 9H 5H JH 6D check ok;hand 4 commit 3d68d4a54bd8e4c0a089c0bb70c1c7007c4f17c72e6dd1964e75c4b2d66b9293;hand 4 won by seat 2 for 15 points;hand 4 reveal JC JH 3D 2H 7C 5H JS TS 2C 3C TH 5C 2D QC 2S JD AS 9D 7D 5D KS QH 8C 9C 6C QD 7H 9H 6D 8H 6H 4H 3S 4D TC 5S KD 6S 8S 3H 4S 8D AH AC AD 9S 7S KH 4C KC TD QS check ok;hand 5 commit 917f8f4a97dc83530fd63406a16f88e9d08f87dc5dbfd38e079cff5497119d56;hand 5 won by seat 1 for 45 points;hand 5 reveal 2C AH QC KS JC 9H 4C 9S 8D 5C QD 6H 8S QS 3D 7D 4D 6D QH KD 2S 6C 4H 8C AD TD 6S TC 3C 9D JD 5D 4S JS 2H 3H KH 7H AC TH 5H 7C AS 3S 8H 7S 5S TS 2D 9C JH KC check ok;match won by seat 1|hand 5 won by seat 1 for 45 points|") == played(238)

# Solo cpu play, hints, and the goal/danger/button lines.
auto_command : Model -> Str
auto_command = |model| {
    if model.phase == "hand_over" {
        "next"
    } else if model.phase != "play" or model.turn != 0 {
        ""
    } else {
        card = best_card(model, 0)
        if card != none_card {
            left = List.keep_if(hand_of(model, 0), |c| c != card)
            named = if rank_of(card) == 8 { " ${letter(suit_letters, named_suit(left))}" } else { "" }
            "play ${card_name(card)}${named}"
        } else if !model.drawn and !List.is_empty(model.stock) {
            "draw"
        } else {
            "pass"
        }
    }
}

cpu_start : Model
cpu_start = run(7, ["cpu"])

cpu_after : Model
cpu_after = update(cpu_start, 1, auto_command(cpu_start))

expect cpu_start.cpu and cpu_start.turn == 0 and !(run(7, ["cpu", "cpu"]).cpu)
expect run(7, ["as spectator", "cpu"]).viewer == "1" and run(7, ["as spectator", "cpu"]).cpu
expect cpu_after.cpu and (cpu_after.phase != "play" or cpu_after.turn == 0) and List.len(cpu_after.pile) >= List.len(cpu_start.pile) + 2
expect card_name(at(cpu_after.pile, List.len(cpu_after.pile) - 1)) == "6D"
expect run(7, ["play 5D", "cpu"]).turn == 0 and List.len(run(7, ["play 5D", "cpu"]).pile) == 3
expect run(7, ["cpu", "new 3"]).cpu and run(7, ["cpu", "new 3"]).seats == 3
expect run(7, ["cpu", "reset"]).cpu and run(7, ["cpu", "reset"]).turn == 0

cpu_next : Model
cpu_next = run_from(played(30), ["cpu", "next"])

expect cpu_next.cpu and cpu_next.hand_no == 2 and (cpu_next.phase != "play" or cpu_next.turn == 0) and List.len(cpu_next.pile) >= 2

solo_match : Model
solo_match = List.fold(List.repeat("", 300), run(7, ["cpu"]), |m, _z| update(m, 1, auto_command(m)))

expect solo_match.phase == "over" or solo_match.hand_no > 1
expect Str.starts_with(run(7, ["hint"]).msg, "HINT") and run(7, ["hint"]).msg == "HINT play 5D (2 left)"
expect update(blocked, 1, "hint").msg == "HINT pass (2 left)"

eight_hint : Model
eight_hint = { ..init(7), hands: [[20, 0, 1], [2, 3]] }

expect update(eight_hint, 1, "hint").msg == "HINT play 8H S (2 left)"

danger_model : Model
danger_model = { ..init(7), hands: [[0, 1], [2]] }

expect Str.contains(view(danger_model), "DANGER seat 2 has one card") and Str.contains(view(danger_model), "GOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left") and Str.contains(view(danger_model), "Buttons: [draw] [hint] [cpu] [help] [reset]")
expect Str.contains(records(run(7, ["cpu"])), "\"cpu\":true") and Str.contains(records(init(7)), "\"cpu\":false") and Str.contains(records(init(7)), "\"leader\":1") and Str.contains(records(init(7)), "\"target\":100")
expect restore(snapshot(cpu_start)) == cpu_start and restore(snapshot(cpu_start)).cpu

legacy_cpu_snapshot : Str
legacy_cpu_snapshot = Str.join_with(List.drop_last(Str.split_on(snapshot(cpu_start), "|"), 2), "|")

cpu_only_snapshot : Str
cpu_only_snapshot = Str.join_with(List.drop_last(Str.split_on(snapshot(cpu_start), "|"), 1), "|")

expect !(restore(legacy_cpu_snapshot).cpu) and restore(legacy_cpu_snapshot) == init(7)
expect restore(cpu_only_snapshot).cpu and restore(cpu_only_snapshot).hints == 0 and restore(cpu_only_snapshot) == cpu_start

# Arcade pass: state-aware buttons whose labels work as typed, bracketed
# and capitalised inputs, extra words rejected for free, a capped hint,
# reset keeping the setup, a graded win and loss played to completion,
# an escalating rematch, and snapshot forgery refused.
expect Str.contains(view(init(7)), "Buttons: [play 5D] [play 8S S] [draw] [hint] [cpu] [help] [reset]")
expect run(7, ["play 5D"]).turn == 1 and run(7, ["play 8S S"]).suit == 0 and List.len(run(7, ["draw"]).stock) == 36 and Str.starts_with(run(7, ["hint"]).msg, "HINT") and run(7, ["cpu"]).cpu and Str.starts_with(run(7, ["help"]).msg, "HELP") and run(7, ["reset"]).hand_no == 1
expect Str.contains(view(played(30)), "Buttons: [next] [cpu] [help] [reset]") and !Str.contains(view(played(30)), "[draw]")
expect Str.contains(view(run(7, ["as 2"])), "Buttons: [as 1] [as spectator] [cpu] [help] [reset]") and run(7, ["as 2", "as 1"]).viewer == "1"
expect run(7, ["[PLAY 5d]"]) == run(7, ["play 5D"]) and run(7, ["[Draw]"]) == run(7, ["draw"]) and run(7, ["AS SPECTATOR"]).viewer == "spectator" and run(7, ["play 8S hearts"]).suit == 1 and run(7, ["solo"]).cpu and run(7, ["?"]).msg == help_text
expect Str.starts_with(run(7, ["draw extra"]).msg, "ERROR: draw takes no extra words") and run(7, ["draw extra"]).stock == init(7).stock and run(7, ["draw extra"]).turn == 0
expect Str.contains(run(7, ["play 5D D"]).msg, "only an eight names a suit") and List.len(hand_of(run(7, ["play 5D D"]), 0)) == 7 and run(7, ["play 5D D"]).turn == 0
expect Str.starts_with(run(7, ["cpu extra"]).msg, "ERROR:") and !(run(7, ["cpu extra"]).cpu) and run(7, ["as 2 extra"]).viewer == "1" and run(7, ["new 3 extra"]).seats == 2 and run_from(run(7, ["play 5D"]), ["reset extra"]).turn == 1
expect Str.contains(run(7, ["dance"]).msg, "try: help") and run(7, ["dance"]).stock == init(7).stock
expect run(7, ["hint", "hint"]).hints == 1 and run(7, ["hint"]).hints == 1
expect Str.contains(update({ ..init(7), hints: 3 }, 1, "hint").msg, "no hints left") and !Str.contains(view({ ..init(7), hints: 3 }), "[hint]")
expect Str.contains(view({ ..init(7), scores: [0, 80], hands: [[0, 1], [2, 3]] }), "DANGER seat 2 is 20 from the target")
expect run(7, ["cpu", "as 2"]).viewer == "1" and Str.contains(run(7, ["cpu", "as 2"]).msg, "cpu play locks you to seat 1") and run(7, ["cpu", "as spectator"]).viewer == "1" and run(7, ["cpu", "cpu", "as 2"]).viewer == "2"
expect run(7, ["new 4", "as 3", "cpu", "reset"]).seats == 4 and run(7, ["new 4", "as 3", "cpu", "reset"]).viewer == "3" and run(7, ["new 4", "as 3", "cpu", "reset"]).cpu and run(7, ["new 4", "as 3", "cpu", "reset"]).turn == 2 and run(7, ["new 4", "as 3", "cpu", "reset"]).scores == [0, 0, 0, 0]
expect run(7, ["as 2", "new 3"]).viewer == "2" and run(7, ["as spectator", "new 3"]).viewer == "spectator"
expect update({ ..played(30), hints: 2 }, 1, "next").hints == 2 and update({ ..played(30), hints: 2 }, 1, "next").target == 100 and update({ ..played(30), hints: 2 }, 1, "next").hand_no == 2
expect Str.starts_with(run(7, ["rematch"]).msg, "ERROR: rematch is for after the match")

win_model : Model
win_model = { ..init(7), scores: [90, 0], hands: [[30], [51]], pile: [28], stock: [0, 1], suit: 2, turn: 0, viewer: "1" }

win_done : Model
win_done = update(win_model, 1, "play 5D")

expect win_done.phase == "over" and win_done.scores == [100, 0] and Str.contains(view(win_done), "GRADE seat 1 S (won by 100, hints used 0)") and Str.contains(view(win_done), "Buttons: [rematch] [cpu] [help] [reset]")
expect Str.contains(records(win_done), "\"grade\":\"S\"") and Str.contains(records(win_done), "\"hints_left\":3")
expect update(win_done, 1, "rematch").target == 150 and update(win_done, 1, "rematch").phase == "play" and update(win_done, 1, "rematch").hand_no == 1 and update(win_done, 1, "rematch").scores == [0, 0] and update(win_done, 1, "rematch").seed == 8 and update(win_done, 1, "rematch").hints == 0
expect update(win_done, 1, "[rematch]").target == 150 and run_from(win_done, ["rematch", "reset"]).target == 150
expect update({ ..win_done, target: 300, scores: [300, 0] }, 1, "rematch").target == 300

lose_model : Model
lose_model = { ..init(7), cpu: Bool.True, scores: [0, 90], hands: [[51, 50], [30]], pile: [28], stock: [0, 1], suit: 2, turn: 1, viewer: "1" }

lose_done : Model
lose_done = run_from(lose_model, ["cpu", "cpu"])

expect lose_done.phase == "over" and leader(lose_done) == 1 and lose_done.scores == [0, 110] and Str.contains(view(lose_done), "match won by seat 2") and Str.contains(view(lose_done), "GRADE seat 1 F (seat 2 won by 110, hints used 0)")
expect update(lose_done, 1, "rematch").cpu and update(lose_done, 1, "rematch").viewer == "1" and update(lose_done, 1, "rematch").target == 150 and update(lose_done, 1, "rematch").phase == "play"

blocked_done : Model
blocked_done = run_from(blocked, ["pass", "as 2", "pass"])

expect restore(snapshot(blocked_done)) == blocked_done

replace_field : Str, U64, Str -> Str
replace_field = |text, index, value| Str.join_with(RocList.replace_at(Str.split_on(text, "|"), index, value), "|")

expect restore(replace_field(snapshot(init(7)), 3, "1")) == init(0)
expect restore(replace_field(snapshot(init(7)), 12, cards_text(fresh_deck))) == init(0)
expect restore(replace_field(snapshot(init(7)), 19, "fake\nButtons: [draw]")) == init(0)
expect restore(replace_field(snapshot(init(7)), 21, "9")) == init(0)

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
    sample = "{\"scores\":[100,20]}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"scores\":[150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"scores\":[100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"scores\":[75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}

# Synthetic changes to concealed card values do not change the display,
# legal labels or public records. Visible cards still affect the view.
expect {
    original = init(7)
    swapped = { ..original, hands: set_hand(original.hands, 1, [0, 1, 2, 3, 4, 5, 6]) }
    mine_changed = { ..original, hands: set_hand(original.hands, 0, [0, 1, 2, 3, 4, 5, 6]) }
    spectator = { ..original, viewer: "spectator" }
    spectator_swapped = { ..swapped, viewer: "spectator" }
    view(original) == view(swapped) and records(original) == records(swapped) and
        view(spectator) == view(spectator_swapped) and records(spectator) == records(spectator_swapped) and
        view(original) != view(mine_changed)
}

expect {
    original = init(7)
    malformed = { ..original, hands: [hand_of(original, 0)] }
    invalid = { ..original, viewer: "unknown" }
    overlong = { ..original, seats: 5, hands: [hand_of(original, 0), hand_of(original, 1), [0], [1], [2]] }
    !Str.contains(view(malformed), " score 0 hand ") and !Str.contains(view(malformed), "your turn: play") and
        !Str.contains(view(malformed), "[play ") and !Str.contains(view(invalid), " score 0 hand ") and
        !Str.contains(view(invalid), "[play ") and !Str.contains(view(overlong), " score 0 hand ")
}
