import lib.RocJson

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
# eight and the suit it names), "draw", "pass", "next" (deal the next hand),
# "new 3" (a new match for two to four seats) and "reset". The viewer acts
# for its own seat.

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
    journal : List(Str),
    result : Str,
    msg : Str,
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

fresh_deck : List(U64)
fresh_deck = List.map_with_index(List.repeat("", 52), |_z, i| i)

shuffle_steps : List(U64)
shuffle_steps = List.map_with_index(List.repeat("", 51), |_z, i| 51 - i)

rank_letters : List(Str)
rank_letters = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "T", "J", "Q", "K"]

suit_letters : List(Str)
suit_letters = ["S", "H", "D", "C"]

init : U64 -> Model
init = |seed| new_match(seed, 2, "1")

new_match : U64, U64, Str -> Model
new_match = |seed, seats, viewer| {
    blank = {
        seed: seed,
        seats: seats,
        target: default_target,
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
        journal: [],
        result: "",
        msg: "",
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
            next = xorshift(acc.rng)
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
commitment = |hand_no, deck| sha256_hex(Str.to_utf8("eights hand ${hand_no.to_str()} deck ${names(deck)}"))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    words = List.keep_if(Str.split_on(trim_ascii(raw), " "), |w| w != "")
    cmd = lower(part(words, 0))
    first_arg = part(words, 1)
    second_arg = part(words, 2)
    if List.is_empty(words) {
        model
    } else if cmd == "reset" {
        init(model.seed)
    } else if cmd == "as" {
        if first_arg == "spectator" or seat_index(model, first_arg) != no_seat {
            { ..model, viewer: first_arg, msg: "" }
        } else {
            fail(model, "unknown seat")
        }
    } else if cmd == "new" {
        if first_arg == "2" or first_arg == "3" or first_arg == "4" {
            new_match(model.seed, at_digit(first_arg), "1")
        } else {
            fail(model, "seats must be 2 to 4")
        }
    } else if cmd == "next" {
        if model.phase == "hand_over" { deal(model, model.hand_no + 1) } else { fail(model, "the hand is not over") }
    } else if cmd != "play" and cmd != "draw" and cmd != "pass" {
        fail(model, "unknown command")
    } else if model.phase != "play" {
        fail(model, "the hand is over")
    } else {
        seat = seat_index(model, model.viewer)
        if seat == no_seat {
            fail(model, "a spectator cannot play")
        } else if seat != model.turn {
            fail(model, "not your turn")
        } else if cmd == "draw" {
            draw_card(model, seat)
        } else if cmd == "pass" {
            pass_turn(model)
        } else {
            play_card(model, seat, first_arg, second_arg)
        }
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
    if card == none_card {
        fail(model, "unknown card")
    } else if !List.any(hand, |c| c == card) {
        fail(model, "not in your hand")
    } else if !playable(model, card) {
        fail(model, "does not match")
    } else if rank_of(card) == 8 and named == no_seat {
        fail(model, "name a suit for the eight")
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
    scores = set_at(model.scores, winner, at(model.scores, winner) + points)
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

suit_index : Str -> U64
suit_index = |word| index_of(suit_letters, word)

## A card written as rank then suit ("7H", "TD", "10d", "qs"); none_card
## when it is not one.
parse_card : Str -> U64
parse_card = |word| {
    bytes = Str.to_utf8(upper(word))
    short = if List.len(bytes) == 3 and at_byte(bytes, 0) == 49 and at_byte(bytes, 1) == 48 { List.concat([84], List.drop_first(bytes, 2)) } else { bytes }
    r = index_of(rank_letters, bytes_to_str(List.take_first(short, 1), ""))
    s = index_of(suit_letters, bytes_to_str(List.drop_first(short, 1), ""))
    if List.len(short) == 2 and r != no_seat and s != no_seat { s * 13 + r } else { none_card }
}

at_byte : List(U8), U64 -> U8
at_byte = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => b
        Err(_) => 0
    }

upper : Str -> Str
upper = |word| bytes_to_str(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }), "")

lower : Str -> Str
lower = |word| bytes_to_str(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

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
    mine = seat_index(model, model.viewer)
    head = "EIGHTS seats=${model.seats.to_str()} hand=${model.hand_no.to_str()} phase=${model.phase} turn=${(model.turn + 1).to_str()} viewer=${model.viewer}"
    top = at(model.pile, List.len(model.pile) - 1)
    table = "top ${card_name(top)} suit ${letter(suit_letters, model.suit)} stock ${List.len(model.stock).to_str()}"
    rows = List.map(seat_list(model.seats), |s| seat_line(model, s, mine))
    options = legal(model, mine)
    play_part = if List.is_empty(options) { [] } else { ["play ${names(options)}"] }
    can_draw = !model.drawn and !List.is_empty(model.stock)
    action = if can_draw { "draw" } else { "pass" }
    turn_lines = if model.phase == "play" and mine == model.turn {
        ["your turn: ${Str.join_with(List.append(play_part, action), " | ")}"]
    } else if model.phase == "over" {
        [model.result, "match won by seat ${(leader(model) + 1).to_str()}"]
    } else if model.phase == "hand_over" {
        [model.result, "next deals hand ${(model.hand_no + 1).to_str()}"]
    } else {
        []
    }
    note = if model.msg == "" { [] } else { [model.msg] }
    Str.join_with(List.concat(List.concat([head, table, "commit ${model.commit}"], rows), List.concat(turn_lines, note)), "\n")
}

seat_line : Model, U64, U64 -> Str
seat_line = |model, s, mine| {
    cards = hand_of(model, s)
    shown = if s == mine and !List.is_empty(cards) { " hand ${names(cards)}" } else { "" }
    "seat ${(s + 1).to_str()} cards ${List.len(cards).to_str()} score ${at(model.scores, s).to_str()}${shown}"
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
records = |model| {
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
            { key: "commit", value: RocJson.String(model.commit) },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "journal", value: RocJson.Array(List.map(model.journal, |entry| RocJson.String(entry))) },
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
## (entries split by ";"), the last hand's result and the message, all split
## by "|". It is the one place that holds the hidden cards.
snapshot : Model -> Str
snapshot = |model| {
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
    tail = [Str.join_with(model.journal, ";"), model.result, model.msg]
    Str.join_with(List.concat(List.concat(fields, List.map(model.hands, cards_text)), tail), "|")
}

cards_text : List(U64) -> Str
cards_text = |cards| List.fold(cards, "", |acc, card| "${acc}${pad(card, 2)}")

## A snapshot is only taken back if play could leave it: two to four seats,
## a full deck, every card once across the stock, the pile and the hands, a
## card on the pile, a known phase and viewer, and a winner only once a
## score reaches the target. Anything else restores a new match.
restore : Str -> Model
restore = |text| {
    fields = Str.split_on(text, "|")
    seats = whole(part(fields, 2))
    count = if seats >= 2 and seats <= 4 { seats } else { 0 }
    piles = List.map(List.sublist(fields, { start: 12, len: 3 + count }), |t| parse_cards(Str.to_utf8(t)))
    numbers = List.map([1, 3, 4, 5, 7, 8], |i| whole(part(fields, i)))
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
    journal_text = part(fields, 15 + count)
    journal = if journal_text == "" { [] } else { Str.split_on(journal_text, ";") }
    candidate = {
        seed: whole(part(fields, 1)),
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
        viewer: viewer,
        journal: journal,
        result: part(fields, 16 + count),
        msg: part(fields, 17 + count),
    }
    shape_ok = part(fields, 0) == "e8" and count != 0 and List.len(fields) == 18 + count
    numbers_ok = List.all(numbers, |n| n != unparsed) and List.all(scores, |n| n != unparsed) and List.len(scores) == count
    drawn_ok = part(fields, 6) == "0" or part(fields, 6) == "1"
    ranges_ok = target >= 1 and hand_no >= 1 and turn < count and passes < count and suit < 4
    piles_ok = List.all(List.sublist(fields, { start: 12, len: 3 + count }), |t| pile_ok(Str.to_utf8(t)))
    every = List.concat(List.concat(stock, pile), List.fold(hands, [], |acc, h| List.concat(acc, h)))
    cards_ok = is_full(deck) and is_full(every) and !List.is_empty(pile)
    phase_ok = phase == "play" or phase == "hand_over" or phase == "over"
    viewer_ok = viewer == "spectator" or seat_index(candidate, viewer) != no_seat
    top = List.fold(scores, 0, |acc, n| if n > acc { n } else { acc })
    score_ok = if phase == "over" { top >= target } else { top < target }
    journal_ok = List.len(journal) <= max_journal
    if shape_ok and numbers_ok and drawn_ok and ranges_ok and piles_ok and cards_ok and phase_ok and viewer_ok and score_ok and journal_ok {
        candidate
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

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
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
    bytes_to_str(List.fold(hs, [], |acc, w| List.concat(acc, word_hex(w))), "")
}


# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "eights attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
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
pad : U64, U64 -> Str
pad = |n, count| {
    text = n.to_str()
    short = count - List.len(Str.to_utf8(text))
    zeros = bytes_to_str(List.drop_last(twenty_zeros, 20 - short), "")
    "${zeros}${text}"
}


at : List(U64), U64 -> U64
at = |counts, index|
    match List.get(counts, index) {
        Ok(n) => n
        Err(_) => 0
    }

set_at : List(U64), U64, U64 -> List(U64)
set_at = |counts, index, value|
    match List.set(counts, index, value) {
        Ok(updated) => updated
        Err(_) => counts
    }

swap_at : List(U64), U64, U64 -> List(U64)
swap_at = |cards, i, j| {
    a = at(cards, i)
    b = at(cards, j)
    set_at(set_at(cards, i, b), j, a)
}

# --- Tests ---------------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

## The greedy match for seed 119: as many of its 238 inputs as asked.
match_inputs : List(Str)
match_inputs = ["as 1", "play 8H H", "as 2", "play 5H", "as 1", "play JH", "as 2", "play 9H", "as 1", "play AH", "as 2", "play AS", "as 1", "play AD", "as 2", "draw", "as 2", "pass", "as 1", "play KD", "as 2", "draw", "as 2", "pass", "as 1", "play KC", "as 2", "play TC", "as 1", "play 9C", "next", "as 2", "play 3H", "as 1", "play 2H", "as 2", "play 2C", "as 1", "play KC", "as 2", "play QC", "as 1", "play 4C", "as 2", "play 4S", "as 1", "play 4H", "as 2", "play 8S D", "as 1", "play 6D", "as 2", "play JD", "as 1", "draw", "as 1", "play 3D", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play 5D", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play 9D", "as 1", "draw", "as 1", "pass", "as 2", "draw", "as 2", "play AD", "as 1", "play AS", "as 2", "play 2S", "as 1", "play JS", "as 2", "play 6S", "as 1", "play QS", "as 2", "play 3S", "as 1", "draw", "as 1", "play TS", "as 2", "draw", "as 2", "pass", "as 1", "play TH", "as 2", "play 7H", "as 1", "play KH", "as 2", "draw", "as 2", "pass", "as 1", "play AH", "as 2", "draw", "as 2", "pass", "as 1", "draw", "as 1", "play AC", "as 2", "play 6C", "as 1", "play JC", "next", "as 1", "play AD", "as 2", "play 8H S", "as 1", "play KS", "as 2", "play 6S", "as 1", "play QS", "as 2", "play QH", "as 1", "play QC", "as 2", "play JC", "as 1", "play 4C", "as 2", "draw", "as 2", "play 4D", "as 1", "play 8S C", "as 2", "draw", "as 2", "pass", "as 1", "play TC", "next", "as 2", "play 2H", "as 1", "play 2C", "as 2", "play 3C", "as 1", "play JC", "as 2", "play JH", "as 1", "play JS", "as 2", "play TS", "as 1", "play TH", "as 2", "play 5H", "as 1", "draw", "as 1", "pass", "as 2", "play 5C", "as 1", "play 7C", "as 2", "play QC", "next", "as 1", "play 8D C", "as 2", "play 5C", "as 1", "play 2C", "as 2", "draw", "as 2", "pass", "as 1", "play QC", "as 2", "play QS", "as 1", "play QD", "as 2", "play 7D", "as 1", "play 8S C", "as 2", "draw", "as 2", "pass", "as 1", "play JC", "as 2", "draw", "as 2", "pass", "as 1", "play 4C"]

played : U64 -> Model
played = |n| run(119, List.take_first(match_inputs, n))

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect sha256_hex([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect List.all(fresh_deck, |c| parse_card(card_name(c)) == c)
expect parse_card("10h") == parse_card("TH") and parse_card("qs") == 11 and parse_card("1H") == none_card and parse_card("") == none_card

# The deal: seven cards a seat for two, the viewer's own hand only, and the commitment.
expect view(init(7)) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw"
expect snapshot(init(7)) == "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||"
expect view(init(0)) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3S suit S stock 37\ncommit ef1628dae1fc11e54fd42c28f7b27e84cde3a26223f8ddee84432c5d1470b800\nseat 1 cards 7 score 0 hand KC TC 7C AH 4S AD 9C\nseat 2 cards 7 score 0\nyour turn: play 4S | draw"
expect view(run(7, ["as 2"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=2\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S"
expect view(run(7, ["as spectator"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=spectator\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0"
expect view(run(7, ["new 3"])) == "EIGHTS seats=3 hand=1 phase=play turn=1 viewer=1\ntop KC suit C stock 36\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 5 score 0 hand 5D 2D KS 6D 7H\nseat 2 cards 5 score 0\nseat 3 cards 5 score 0\nyour turn: play KS | draw"
expect view(run(7, ["new 4"])) == "EIGHTS seats=4 hand=1 phase=play turn=1 viewer=1\ntop 7D suit D stock 31\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 5 score 0 hand 5D 8S 4S 7H KD\nseat 2 cards 5 score 0\nseat 3 cards 5 score 0\nseat 4 cards 5 score 0\nyour turn: play 5D 8S 7H KD | draw"

# Errors leave the table as it was and say why.
expect view(run(7, ["as 2", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=2\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S\nERROR: not your turn"
expect view(run(7, ["as spectator", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=spectator\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0\nseat 2 cards 7 score 0\nERROR: a spectator cannot play"
expect view(run(7, ["as 5"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: unknown seat"
expect view(run(7, ["as 3"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: unknown seat"
expect view(run(7, ["new 5"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: seats must be 2 to 4"
expect view(run(7, ["next"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: the hand is not over"
expect view(run(7, ["dance"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: unknown command"
expect view(run(7, ["play ZZ"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: unknown card"
expect view(run(7, ["play"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: unknown card"
expect view(run(7, ["draw", "draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 36\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | pass\nERROR: already drew"
expect view(run(7, ["pass"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: draw first"
expect view(run(7, ["play AS"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: not in your hand"
expect view(run(7, ["play QH"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: does not match"
expect view(run(7, ["play 8S"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: name a suit for the eight"
expect view(run(7, ["play 8S X"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 7 score 0 hand 5D QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | draw\nERROR: name a suit for the eight"
expect run(7, [""]) == init(7) and run(7, ["   "]) == init(7)

# Plays: a matching card, an eight that names a suit, and a draw then pass.
expect view(run(7, ["play 5D"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\ntop 5D suit D stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 6 score 0 hand QH 8S KS 4S TC 7H\nseat 2 cards 7 score 0"
expect view(run(7, ["play 8S c"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\ntop 8S suit C stock 37\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 6 score 0 hand 5D QH KS 4S TC 7H\nseat 2 cards 7 score 0"
expect view(run(7, ["draw"])) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 36\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0\nyour turn: play 5D 8S | pass"
expect view(run(7, ["draw", "pass"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\ntop 3D suit D stock 36\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 8 score 0 hand 5D QH 8S KS 4S TC 7H KC\nseat 2 cards 7 score 0"
expect view(run(7, ["draw", "pass", "as 2"])) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=2\ntop 3D suit D stock 36\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 8 score 0\nseat 2 cards 7 score 0 hand 4H 2D 5H AC 6D 4D 7S\nyour turn: play 2D 6D 4D | draw"
expect run(7, ["PLAY 5d"]) == run(7, ["play 5D"])

# The whole seed-119 match, hand by hand, to a winner.
expect view(played(30)) == "EIGHTS seats=2 hand=1 phase=hand_over turn=1 viewer=1\ntop 9C suit C stock 35\ncommit 86dc8a635ac67fb8b5a14a1e449f550d6a6339a9f2db109f05d1f12b8bb13b60\nseat 1 cards 0 score 32\nseat 2 cards 5 score 0\nhand 1 won by seat 1 for 32 points\nnext deals hand 2"
expect view(played(145)) == "EIGHTS seats=2 hand=2 phase=hand_over turn=1 viewer=1\ntop JC suit C stock 20\ncommit 8b824f18017e5026c3fd0e4455263a6e06862c2894a4f448107b35e9ef8ed076\nseat 1 cards 0 score 45\nseat 2 cards 2 score 0\nhand 2 won by seat 1 for 13 points\nnext deals hand 3"
expect view(played(176)) == "EIGHTS seats=2 hand=3 phase=hand_over turn=1 viewer=1\ntop TC suit C stock 35\ncommit 5dbd36bfb034d96e5875f0b7cee20c95c1850daaf663e852209bc3fcd6c5c7a9\nseat 1 cards 0 score 71\nseat 2 cards 4 score 0\nhand 3 won by seat 1 for 26 points\nnext deals hand 4"
expect view(played(205)) == "EIGHTS seats=2 hand=4 phase=hand_over turn=2 viewer=2\ntop QC suit C stock 36\ncommit a8597fdec05a52e86dd0eae6c3d5b5e3a454ca3c3b571303df3f13ba7a7acfb1\nseat 1 cards 3 score 71\nseat 2 cards 0 score 15\nhand 4 won by seat 2 for 15 points\nnext deals hand 5"
expect view(played(238)) == "EIGHTS seats=2 hand=5 phase=over turn=1 viewer=1\ntop 4C suit C stock 34\ncommit 255bd32952f07dd6a4e51c0dd190f11e456cff5dcd81c4449caa9715a29ee9af\nseat 1 cards 0 score 116\nseat 2 cards 7 score 15\nhand 5 won by seat 1 for 45 points\nmatch won by seat 1"
expect view(update(played(238), 1, "play AS")) == "EIGHTS seats=2 hand=5 phase=over turn=1 viewer=1\ntop 4C suit C stock 34\ncommit 255bd32952f07dd6a4e51c0dd190f11e456cff5dcd81c4449caa9715a29ee9af\nseat 1 cards 0 score 116\nseat 2 cards 7 score 15\nhand 5 won by seat 1 for 45 points\nmatch won by seat 1\nERROR: the hand is over"
expect view(update(played(238), 1, "next")) == "EIGHTS seats=2 hand=5 phase=over turn=1 viewer=1\ntop 4C suit C stock 34\ncommit 255bd32952f07dd6a4e51c0dd190f11e456cff5dcd81c4449caa9715a29ee9af\nseat 1 cards 0 score 116\nseat 2 cards 7 score 15\nhand 5 won by seat 1 for 45 points\nmatch won by seat 1\nERROR: the hand is not over"
expect List.len(played(238).journal) == 16
expect List.all(played(238).journal, |j| !Str.contains(j, "check bad"))
expect update(played(238), 1, "reset") == init(119)

# Records: counts and the summary, never a card in a hand or the stock.
expect Str.contains(records(played(238)), "\"outcome\":\"1\"") and Str.contains(records(played(238)), "\"summary\":\"Seat 1 wins with 116 points\"")
expect Str.contains(records(init(7)), "\"outcome\":\"in_progress\"") and Str.contains(records(init(7)), "\"summary\":\"In progress (hand 1)\"")
expect Str.contains(records(init(7)), "\"cards\":[7,7]") and Str.contains(records(init(7)), "\"app_id\":\"eights\"")
expect List.all(["KC", "KD", "2C", "3C", "JH", "7D", "JS", "9D", "6C", "7C", "JC", "JD", "KH", "QD", "8C", "AH", "TS", "8H", "AS", "5S", "2H", "3H", "9S", "AD", "6S", "2S", "5C", "9H", "TH", "QC", "8D", "TD", "3S", "4C", "QS", "6H", "9C", "5D", "QH", "8S", "KS", "4S", "TC", "7H", "4H", "2D", "5H", "AC", "6D", "4D", "7S"], |t| !Str.contains(records(init(7)), "\"${t}\"") and !Str.contains(records(init(7)), " ${t}"))

# A blocked hand: the stock is empty and every seat passes.
blocked : Model
blocked = restore("e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847||3841323445493625374613092000041415082605014321225033350242111847302407120348191627173931290628|5140|231044|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||")
expect view(blocked) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 0\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0\nyour turn: pass"
expect view(update(blocked, 1, "draw")) == "EIGHTS seats=2 hand=1 phase=play turn=1 viewer=1\ntop 3D suit D stock 0\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0\nyour turn: pass\nERROR: the stock is empty"
expect view(update(blocked, 1, "pass")) == "EIGHTS seats=2 hand=1 phase=play turn=2 viewer=1\ntop 3D suit D stock 0\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 2 score 0 hand KC 2C\nseat 2 cards 3 score 0"
expect view(run_from(blocked, ["pass", "as 2", "pass"])) == "EIGHTS seats=2 hand=1 phase=hand_over turn=2 viewer=2\ntop 3D suit D stock 0\ncommit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f\nseat 1 cards 2 score 26\nseat 2 cards 3 score 0 hand JH JS 6C\nhand 1 blocked, won by seat 1 for 26 points\nnext deals hand 2"
expect view(run_from(blocked, ["pass", "as 2", "pass", "next"])) == "EIGHTS seats=2 hand=2 phase=play turn=2 viewer=2\ntop 5H suit H stock 37\ncommit 9163867c156c461cdd56c28b1f9680ccc32ecbca3868452cd1ea8bc3e0d57721\nseat 1 cards 7 score 26\nseat 2 cards 7 score 0 hand 8D JC 2H 9H 7C 6D JS\nyour turn: play 8D 2H 9H | draw"

run_from : Model, List(Str) -> Model
run_from = |start, inputs| List.fold(inputs, start, |m, ev| update(m, 1, ev))

# Snapshots round-trip, a restored match plays on the same, and states play
# could not leave restore a new match.
expect List.all([0, 1, 2, 30, 30, 31, 150, 238], |n| restore(snapshot(played(n))) == played(n))
expect run_from(restore(snapshot(played(100))), List.drop_first(match_inputs, 100)) == played(238)
expect restore(snapshot(run(7, ["new 4", "as 3", "play ZZ"]))) == run(7, ["new 4", "as 3", "play ZZ"])
expect List.all(["", "nonsense", "e9|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|18446744073709551616|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|-1|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|5|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|3|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|0|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|0|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|2|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|2|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|2|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|4|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|won|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|3|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|0|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|100,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|over|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111830|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847||30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|285|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|3028|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f|", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f|||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111847|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x;x|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||", "e8|7|2|100|1|0|0|0|2|play|1|0,0|30162427071712390331482919062851384041233210344445493625374613092000041415082605014321225033350242111852|51384041233210344445493625374613092000041415082605014321225033350242111847|28|30240712034819|16271739312906|hand 1 commit b9f44abc7c734ea3de4c9d4e07e10a4bcf300c815ff5750b9814cd240ca4eb1f||"], |s| restore(s) == init(0))
expect restore("e8|119|2|100|5|0|0|0|3|over|1|116,15|40135012492142083343371807112832293124380144164626350548413436300310141525193922174500022006040927472351|24380144164626350548413436300310141525193922174500022006040927472351|2833434050113732074942||13122108182931|hand 1 commit 86dc8a635ac67fb8b5a14a1e449f550d6a6339a9f2db109f05d1f12b8bb13b60;hand 1 won by seat 1 for 32 points;hand 1 reveal JH TC KC 6S AD 5C AH AS 8H 4C KD 5H 9C 9H 7S JS 7H QC 2S 4H 4D QH 3D 6C 8S KH TS AC 3H JD TD JC 3S 8D 7C 9S 5D 2H 2C 9D 7D 2D QD TH 4S 5S KS 3C 8C 6D 6H QS check ok;hand 2 commit 8b824f18017e5026c3fd0e4455263a6e06862c2894a4f448107b35e9ef8ed076;hand 2 won by seat 1 for 13 points;hand 2 reveal KC JD 2H 2C 4C 2S TH 4S KH 3H 6D QC 4H 8S 6H 3D 7H AS 5D JS 6S QS 3S JC 9D AH AD TS 4D 6C 9S AC 8H TC JH 7S QD 9C 9H 8C KS QH 5S 8D KD 7D 5H 3C 7C 2D TD 5C check ok;hand 3 commit 5dbd36bfb034d96e5875f0b7cee20c95c1850daaf663e852209bc3fcd6c5c7a9;hand 3 won by seat 1 for 26 points;hand 3 reveal QC 8H 4C 6S AD TH KS 9D QS JC 8S 5D TC QH AH 4D 2D 3S 6H JD 5C AC 7H 2C 7C 3H 3D 4S 2S TD 2H KD 7S KC JS KH 5S 4H 9C 7D QD 8D 6C AS 8C 9S TS 3C 9H 5H JH 6D check ok;hand 4 commit a8597fdec05a52e86dd0eae6c3d5b5e3a454ca3c3b571303df3f13ba7a7acfb1;hand 4 won by seat 2 for 15 points;hand 4 reveal JC JH 3D 2H 7C 5H JS TS 2C 3C TH 5C 2D QC 2S JD AS 9D 7D 5D KS QH 8C 9C 6C QD 7H 9H 6D 8H 6H 4H 3S 4D TC 5S KD 6S 8S 3H 4S 8D AH AC AD 9S 7S KH 4C KC TD QS check ok;hand 5 commit 255bd32952f07dd6a4e51c0dd190f11e456cff5dcd81c4449caa9715a29ee9af;hand 5 won by seat 1 for 45 points;hand 5 reveal 2C AH QC KS JC 9H 4C 9S 8D 5C QD 6H 8S QS 3D 7D 4D 6D QH KD 2S 6C 4H 8C AD TD 6S TC 3C 9D JD 5D 4S JS 2H 3H KH 7H AC TH 5H 7C AS 3S 8H 7S 5S TS 2D 9C JH KC check ok;match won by seat 1|hand 5 won by seat 1 for 45 points|") == played(238)
