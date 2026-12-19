import lib.Ui
import lib.Line
import lib.RocJson

## oh-hell: Oh Hell for 3 to 5 seats with exact bids, trump from the
## up-card, per-viewer hands, a committed shuffle and a post-hand reveal.
##
## Pure and deterministic: the deck is shuffled from the match seed and the
## hand number, never from a clock, so the same commands give the same game
## on every platform.
##
## - Seats `p1` to `p5` play clockwise; `seats <3-5>` picks how many before
##   the first bid. The deal rotates; the seat left of the dealer bids
##   first and leads the first trick.
## - A match is 19 hands. Hand sizes climb from 1 card to 10 and fall back
##   to 1. After the deal the next card of the deck is turned up, and its
##   suit is trump for the hand.
## - Each seat bids once, in turn, an exact number of tricks from 0 to the
##   hand size. Bids are public as they are made.
## - Players follow suit when they can, and any card may be led. The
##   highest trump takes the trick, otherwise the highest card of the suit
##   led.
## - A seat that takes exactly its bid scores 10 plus the bid; any other
##   result scores nothing. The highest total after the last hand wins, and
##   a tie is shared.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; a spectator sees no hand. Other hands appear
##   only as card counts, and records carry no hidden card.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck and every original hand, and checks the
##   deck against the commitment.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    seats : U64,
    hand_no : U64,
    deck : List(U64),
    commit : Str,
    up_card : U64,
    hands : List(List(U64)),
    dealt : List(List(U64)),
    bids : List(U64),
    phase : Str,
    turn : U64,
    trick : List(Play),
    last_trick : List(Play),
    last_winner : U64,
    tricks : U64,
    won : List(U64),
    scores : List(U64),
    winners : List(U64),
    viewer : Str,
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
seat_names = ["p1", "p2", "p3", "p4", "p5"]

max_seats : U64
max_seats = 5

default_seats : U64
default_seats = 4

## Hands in a match: sizes 1 to 10, then 9 down to 1.
total_hands : U64
total_hands = 19

no_bid : U64
no_bid = 99

max_journal : U64
max_journal = 200

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, default_seats, "p1")

new_match : U64, U64, Str -> Model
new_match = |seed, seats, viewer| {
    blank = {
        seed: seed,
        seats: seats,
        hand_no: 0,
        deck: [],
        commit: "",
        up_card: 52,
        hands: List.repeat([], seats),
        dealt: List.repeat([], seats),
        bids: List.repeat(no_bid, seats),
        phase: "bid",
        turn: 0,
        trick: [],
        last_trick: [],
        last_winner: 0,
        tricks: 0,
        won: List.repeat(0, seats),
        scores: List.repeat(0, seats),
        winners: [],
        viewer: viewer,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -----------------------------------------------------------------

## Cards per seat in a hand: 1 to 10, then back down to 1.
hand_size : U64 -> U64
hand_size = |hand_no| if hand_no <= 10 { hand_no } else if hand_no < 20 { 20 - hand_no } else { 0 }

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 29) }
    done_shuffle = List.fold(seq(52), start, |acc, _| {
        next = xorshift(acc.rng)
        n = List.len(acc.left)
        pick = (next / 1024) % n
        card = List.get(acc.left, pick) ?? 0
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, card), rng: next }
    })
    done_shuffle.out
}

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| sha256_hex(Str.to_utf8("oh-hell hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## The dealer of a hand rotates clockwise from `p1`.
dealer_of : U64, U64 -> U64
dealer_of = |hand_no, seats| (hand_no + seats - 1) % seats

## The seat left of the dealer bids first and leads the first trick.
first_seat : U64, U64 -> U64
first_seat = |hand_no, seats| hand_no % seats

## Deal the next hand: card `k` of the shuffled deck goes to the seat `k`
## places left of the dealer, and the card after the last one dealt is
## turned up for trump.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    seats = model.seats
    size = hand_size(hand_no)
    deck = shuffled(model.seed, hand_no)
    first = first_seat(hand_no, seats)
    dealt_count = seats * size
    hands = List.map(seq(seats), |s| sort_cards(List.map(List.keep_if(seq(dealt_count), |k| (first + k) % seats == s), |k| List.get(deck, k) ?? 0)))
    up = List.get(deck, dealt_count) ?? 52
    commit = commitment(hand_no, deck)
    base = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commit,
        up_card: up,
        hands: hands,
        dealt: hands,
        bids: List.repeat(no_bid, seats),
        phase: "bid",
        turn: first,
        trick: [],
        tricks: 0,
        won: List.repeat(0, seats),
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} of ${U64.to_str(total_hands)}: ${U64.to_str(size)} cards each, dealt by ${seat_name(dealer_of(hand_no, seats))}, up-card ${card_name(up)}, deck commitment ${commit}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} cards ${U64.to_str(size)} trump ${suit_name(suit(up))} up ${card_name(up)} dealer ${seat_name(dealer_of(hand_no, seats))} BID ${seat_name(first)}" }
}

trump_suit : Model -> U64
trump_suit = |model| suit(model.up_card)

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "seats" => handle_seats(model, arg(cmd.args, 0))
        "bid" => handle_bid(model, arg(cmd.args, 0))
        "play" => handle_play(model, arg(cmd.args, 0))
        "new" => handle_new(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE oh-hell" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1..p5|spectator | seats <3-5> | bid <0-hand size> | play <card> | new <seed> | quit. Cards are rank then suit: 2C, 10D or TD, QS, AH"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < model.seats or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

## Whether no bid has been made in the match yet.
untouched : Model -> Bool
untouched = |model| model.hand_no == 1 and model.phase == "bid" and List.all(model.bids, |b| b == no_bid)

handle_seats : Model, Str -> Model
handle_seats = |model, text| {
    n = parse_u64_or(text, 0)
    if !(untouched(model)) {
        { ..model, last_msg: "ERROR: seats_fixed_once_bidding_starts" }
    } else if n < 3 or n > max_seats {
        { ..model, last_msg: "ERROR: seats_must_be_3_to_5" }
    } else {
        keep = model.viewer == "spectator" or seat_index(model.viewer) < n
        fresh = new_match(model.seed, n, if keep { model.viewer } else { "p1" })
        { ..fresh, steps: model.steps, last_msg: "SEATS ${U64.to_str(n)} ${fresh.last_msg}" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, text| {
    seed = parse_u64_or(text, 0)
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(seed % 1000000007, model.seats, model.viewer)
        { ..fresh, last_msg: "NEW match seats=${U64.to_str(model.seats)} ${fresh.last_msg}" }
    }
}

## The seat the viewer acts for, or `max_seats` for a spectator.
acting_seat : Model -> U64
acting_seat = |model| {
    idx = seat_index(model.viewer)
    if idx < model.seats { idx } else { max_seats }
}

handle_bid : Model, Str -> Model
handle_bid = |model, text| {
    seat = acting_seat(model)
    size = hand_size(model.hand_no)
    bid = parse_u64_or(text, no_bid)
    if seat >= model.seats {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "bid" {
        { ..model, last_msg: "ERROR: not_bidding" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else if bid > size {
        { ..model, last_msg: "ERROR: bid_must_be_0_to_${U64.to_str(size)}" }
    } else {
        bids = put_at(model.bids, seat, bid)
        after = log({ ..model, bids: bids, turn: (seat + 1) % model.seats }, "${seat_name(seat)} bids ${U64.to_str(bid)}")
        if List.all(bids, |b| b != no_bid) {
            first = first_seat(model.hand_no, model.seats)
            total = List.fold(bids, 0, |acc, b| acc + b)
            { ..after, phase: "play", turn: first, last_msg: "BID ${seat_name(seat)} ${U64.to_str(bid)} total ${U64.to_str(total)} of ${U64.to_str(size)} PLAY ${seat_name(first)} leads" }
        } else {
            { ..after, last_msg: "BID ${seat_name(seat)} ${U64.to_str(bid)} NEXT ${seat_name(after.turn)}" }
        }
    }
}

bid_word : U64 -> Str
bid_word = |bid| if bid == no_bid { "-" } else { U64.to_str(bid) }

# --- Play ----------------------------------------------------------------------

## Why `seat` may not play `card` now, or `""`.
illegal : Model, U64, U64 -> Str
illegal = |model, seat, card| {
    hand = hand_of(model, seat)
    if !holds(hand, card) {
        "not_in_hand"
    } else {
        match List.first(model.trick) {
            Err(_) => ""
            Ok(lead) =>
                if suit(card) != suit(lead.card) and List.any(hand, |c| suit(c) == suit(lead.card)) {
                    "must_follow_suit"
                } else {
                    ""
                }
        }
    }
}

legal_cards : Model, U64 -> List(U64)
legal_cards = |model, seat| List.keep_if(hand_of(model, seat), |c| illegal(model, seat, c) == "")

handle_play : Model, Str -> Model
handle_play = |model, text| {
    card = parse_card(text)
    seat = acting_seat(model)
    if seat >= model.seats {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "play" {
        { ..model, last_msg: "ERROR: not_playing" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else if card >= 52 {
        { ..model, last_msg: "ERROR: invalid_card" }
    } else {
        problem = illegal(model, seat, card)
        if problem != "" {
            { ..model, last_msg: "ERROR: ${problem}" }
        } else {
            played = {
                ..model,
                hands: put_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
                trick: List.append(model.trick, { seat: seat, card: card }),
                turn: (seat + 1) % model.seats,
                last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)}",
            }
            if List.len(played.trick) == model.seats { finish_trick(played) } else { played }
        }
    }
}

## The play that takes a trick: the highest trump, or else the highest card
## of the suit led.
trick_winner : List(Play), U64 -> Play
trick_winner = |trick, trump| {
    lead = List.first(trick) ?? { seat: 0, card: 0 }
    List.fold(trick, lead, |acc, p| {
        acc_trump = suit(acc.card) == trump
        p_trump = suit(p.card) == trump
        if p_trump and !acc_trump {
            p
        } else if suit(p.card) == suit(acc.card) and rank(p.card) > rank(acc.card) {
            p
        } else {
            acc
        }
    })
}

finish_trick : Model -> Model
finish_trick = |model| {
    winner = trick_winner(model.trick, trump_suit(model)).seat
    shown = Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")
    tricks = model.tricks + 1
    won = put_at(model.won, winner, at(model.won, winner) + 1)
    after = log(
        { ..model, trick: [], last_trick: model.trick, last_winner: winner, tricks: tricks, won: won, turn: winner, last_msg: "TRICK ${U64.to_str(tricks)} ${seat_name(winner)}" },
        "trick ${U64.to_str(tricks)}: ${shown}; ${seat_name(winner)} takes it",
    )
    if tricks == hand_size(model.hand_no) { end_hand(after) } else { after }
}

# --- Scoring -------------------------------------------------------------------

## A seat's points for a hand: 10 plus the bid when it took exactly its
## bid, otherwise nothing.
hand_points : U64, U64 -> U64
hand_points = |bid, took| if bid == took { 10 + bid } else { 0 }

## Score the hand, reveal it, and deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    seats = seq(model.seats)
    points = List.map(seats, |s| hand_points(at(model.bids, s), at(model.won, s)))
    scores = List.map(seats, |s| at(model.scores, s) + at(points, s))
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    dealt_lines = List.map(seats, |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}")
    revealed = List.fold(
        List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], dealt_lines),
        model,
        |acc, line| log(acc, line),
    )
    notes = Str.join_with(List.map(seats, |s| "${seat_name(s)} bid ${U64.to_str(at(model.bids, s))} took ${U64.to_str(at(model.won, s))} +${U64.to_str(at(points, s))}"), ", ")
    score_text = scores_text(scores)
    scored = log({ ..revealed, scores: scores }, "hand ${hand}: ${notes}; scores ${score_text}")
    if model.hand_no >= total_hands {
        best = List.fold(scores, 0, |acc, s| if s > acc { s } else { acc })
        winners = List.keep_if(seats, |s| at(scores, s) == best)
        names = Str.join_with(List.map(winners, seat_name), " ")
        word = if List.len(winners) > 1 { "tied" } else { "won" }
        over = log({ ..scored, phase: "over", winners: winners }, "match over, ${names} ${word} with ${U64.to_str(best)}")
        { ..over, last_msg: "OVER ${names} ${word} ${score_text} commitment ${check}" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}. ${next.last_msg}" }
    }
}

scores_text : List(U64) -> Str
scores_text = |scores| Str.join_with(List.map_with_index(scores, |s, i| "${seat_name(i)}=${U64.to_str(s)}"), " ")

# --- Projection ----------------------------------------------------------------

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    seats = seq(model.seats)
    counts = Str.join_with(List.map(seats, |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    bids = Str.join_with(List.map(seats, |s| "${seat_name(s)}=${bid_word(at(model.bids, s))}"), " ")
    won = Str.join_with(List.map(seats, |s| "${seat_name(s)}=${U64.to_str(at(model.won, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    last = if List.is_empty(model.last_trick) {
        []
    } else {
        ["last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"]
    }
    public = List.concat(
        [
            "hand ${U64.to_str(model.hand_no)} of ${U64.to_str(total_hands)}, ${U64.to_str(hand_size(model.hand_no))} cards each",
            "trump: ${suit_name(trump_suit(model))} (up-card ${card_name(model.up_card)})",
            "scores: ${scores_text(model.scores)}",
            "bids: ${bids}",
            "tricks won: ${won}",
            "cards held: ${counts}",
            "trick: ${trick}",
        ],
        last,
    )
    if idx >= model.seats {
        public
    } else {
        hand = hand_of(model, idx)
        own = List.map([2, 3, 1, 0], |st| {
            cards = List.keep_if(hand, |c| suit(c) == st)
            "${suit_name(st)}: ${Str.join_with(List.map(cards, rank_name), " ")}"
        })
        prompt = if model.turn != idx {
            []
        } else if model.phase == "bid" {
            ["your bid: 0 to ${U64.to_str(hand_size(model.hand_no))}"]
        } else if model.phase == "play" {
            ["your turn, legal: ${deck_text(legal_cards(model, idx))}"]
        } else {
            []
        }
        List.concat(List.concat(own, prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = match model.phase {
        "bid" => "turn=${seat_name(model.turn)} bidding"
        "play" => "turn=${seat_name(model.turn)} trick=${U64.to_str(model.tricks + 1)}"
        _ => "winners=${Str.join_with(List.map(model.winners, seat_name), ",")}"
    }
    "OH-HELL viewer=${model.viewer} seats=${U64.to_str(model.seats)} hand=${U64.to_str(model.hand_no)}/${U64.to_str(total_hands)} dealer=${seat_name(dealer_of(model.hand_no, model.seats))} trump=${suit_name(trump_suit(model))} phase=${model.phase} ${state}"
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
        Ui.page("Oh Hell", [
            Ui.heading(1, "Oh Hell as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("oh-hell", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Oh Hell", root, [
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

## Records carry only public facts: counts, the up-card, bids, tricks,
## scores, the open trick, the commitment and the journal, whose reveals
## come after the hand ends.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("oh-hell") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "seats", value: num(model.seats) },
    { key: "hand", value: num(model.hand_no) },
    { key: "hand_size", value: num(hand_size(model.hand_no)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "up_card", value: RocJson.String(card_name(model.up_card)) },
    { key: "trump", value: RocJson.String(suit_name(trump_suit(model))) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(model.seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, |b| RocJson.String(bid_word(b)))) },
    { key: "tricks_won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("oh-hell") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seq(model.seats), |s| RocJson.String(seat_name(s)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { Str.join_with(List.map(model.winners, seat_name), " ") } else { "in_progress" }) },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

cards_json : List(List(U64)) -> RocJson
cards_json = |lists| RocJson.Array(List.map(lists, |cards| RocJson.String(deck_text(cards))))

plays_text : List(Play) -> Str
plays_text = |plays| Str.join_with(List.map(plays, |p| "${seat_name(p.seat)}:${card_name(p.card)}"), " ")

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("OHHELL1") },
    { key: "seed", value: num(model.seed) },
    { key: "seats", value: num(model.seats) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "hands", value: cards_json(model.hands) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, num)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: num(model.turn) },
    { key: "trick", value: RocJson.String(plays_text(model.trick)) },
    { key: "last_trick", value: RocJson.String(plays_text(model.last_trick)) },
    { key: "last_winner", value: num(model.last_winner) },
    { key: "tricks", value: num(model.tricks) },
    { key: "won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "winners", value: RocJson.Array(List.map(model.winners, num)) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment, the up-card and the original hands are always the
## dealer's own, and then checks that every stored card was dealt to the
## seat that holds or played it, and that the counts add up.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "OHHELL1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            seats = json_u64_or(obj, "seats", 0)
            hand_no = json_u64_or(obj, "hand_no", 0)
            phase = json_str_or(obj, "phase", "")
            viewer = json_str_or(obj, "viewer", "p1")
            if seed == 0 or seed >= 1000000007 or seats < 3 or seats > max_seats or hand_no == 0 or hand_no > total_hands or !List.any(["bid", "play", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, seats, "p1"), hand_no: hand_no - 1 })
                size = hand_size(hand_no)
                hands = List.map(json_array(obj, "hands"), |v| parse_cards(json_as_str(v)))
                bids = List.map(json_array(obj, "bids"), |v| json_num_or(v, no_bid))
                trick = parse_plays(json_str_or(obj, "trick", ""))
                last_trick = parse_plays(json_str_or(obj, "last_trick", ""))
                won = List.map(json_array(obj, "won"), |v| json_num(v))
                scores = List.map(json_array(obj, "scores"), |v| json_num(v))
                winners = List.map(json_array(obj, "winners"), |v| json_num_or(v, max_seats))
                tricks = json_u64_or(obj, "tricks", 0)
                turn = json_u64_or(obj, "turn", 0)
                held = List.fold(hands, List.map(trick, |p| p.card), |acc, h| List.concat(acc, h))
                shape_ok = List.len(hands) == seats and List.len(bids) == seats and List.len(won) == seats and List.len(scores) == seats and tricks <= size and turn < seats and List.len(trick) < seats
                owned_ok = List.all(seq(seats), |s| List.all(list_at(hands, s), |c| holds(list_at(dealt.dealt, s), c))) and List.all(trick, |p| p.seat < seats and holds(list_at(dealt.dealt, p.seat), p.card))
                cards_ok = distinct(held) == List.len(held) and List.len(held) == seats * size - tricks * seats
                bids_ok = List.all(bids, |b| b <= size or b == no_bid) and (phase == "bid" or List.all(bids, |b| b != no_bid))
                counts_ok = List.fold(won, 0, |acc, w| acc + w) == tricks and List.all(winners, |w| w < seats) and (phase == "over") == !(List.is_empty(winners))
                if !shape_ok or !owned_ok or !cards_ok or !bids_ok or !counts_ok {
                    init(0)
                } else {
                    {
                        ..dealt,
                        hands: List.map(hands, sort_cards),
                        bids: bids,
                        phase: phase,
                        turn: turn,
                        trick: trick,
                        last_trick: last_trick,
                        last_winner: json_u64_or(obj, "last_winner", 0) % seats,
                        tricks: tricks,
                        won: won,
                        scores: scores,
                        winners: winners,
                        viewer: if seat_index(viewer) < seats or viewer == "spectator" { viewer } else { "p1" },
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY oh-hell")),
                    }
                }
            }
        }
}

parse_plays : Str -> List(Play)
parse_plays = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.fold(parts, [], |acc, part| {
        pieces = Str.split_on(part, ":")
        seat = seat_index(List.get(pieces, 0) ?? "")
        card = parse_card(List.get(pieces, 1) ?? "")
        if seat < max_seats and card < 52 { List.append(acc, { seat: seat, card: card }) } else { acc }
    })
}

parse_cards : Str -> List(U64)
parse_cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 52)
}

json_num_or : RocJson, U64 -> U64
json_num_or = |v, fallback| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, fallback)
    Err(_) => fallback
}

# --- Cards ---------------------------------------------------------------------

## A card is `suit * 13 + rank`: suits clubs, diamonds, spades, hearts and
## ranks two to ace.
suit : U64 -> U64
suit = |card| card / 13

rank : U64 -> U64
rank = |card| card % 13



rank_chars : List(U8)
rank_chars = Str.to_utf8("23456789TJQKA")

suit_chars : List(U8)
suit_chars = Str.to_utf8("CDSH")

rank_name : U64 -> Str
rank_name = |card| bytes_to_str([List.get(rank_chars, rank(card)) ?? 63])

suit_name : U64 -> Str
suit_name = |st| if st == 0 { "clubs" } else if st == 1 { "diamonds" } else if st == 2 { "spades" } else { "hearts" }

card_name : U64 -> Str
card_name = |card| bytes_to_str([List.get(rank_chars, rank(card)) ?? 63, List.get(suit_chars, suit(card)) ?? 63])

## `QS`, `10h`, `th`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    len = List.len(bytes)
    suit_byte = List.last(bytes) ?? 0
    rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
    st = index_of(suit_chars, suit_byte)
    rk = if rank_bytes == [49, 48] { 8 } else if List.len(rank_bytes) == 1 { index_of(rank_chars, List.first(rank_bytes) ?? 0) } else { 13 }
    if st < 4 and rk < 13 { st * 13 + rk } else { 52 }
}

index_of : List(U8), U8 -> U64
index_of = |bytes, b| List.fold(seq(List.len(bytes)), List.len(bytes), |found, i| if found == List.len(bytes) and (List.get(bytes, i) ?? 0) == b { i } else { found })

sort_cards : List(U64) -> List(U64)
sort_cards = |cards| List.keep_if(seq(52), |c| holds(cards, c))

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if holds(acc, c) { acc } else { List.append(acc, c) }))

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(seq(max_seats), max_seats, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| list_at(model.hands, seat)

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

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

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, 0)
    Err(_) => 0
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


# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## Every seat bids the same number in turn.
bid_all : Model, Str -> Model
bid_all = |model, word| List.fold(seq(model.seats), model, |m, _| run(m, ["as ${seat_name(m.turn)}", "bid ${word}"]))

## The seat on turn plays its first legal card, `count` times.
autoplay : Model, U64 -> Model
autoplay = |model, count| {
    if count == 0 or model.phase != "play" {
        model
    } else {
        seat = model.turn
        card = List.first(legal_cards(model, seat)) ?? 52
        autoplay(run(model, ["as ${seat_name(seat)}", "play ${card_name(card)}"]), count - 1)
    }
}

## Bid 0 everywhere and play out the current hand.
play_hand : Model -> Model
play_hand = |model| autoplay(bid_all(model, "0"), model.seats * hand_size(model.hand_no))

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
expect parse_card("10s") == parse_card("TS") and parse_card("1S") == 52 and parse_card("") == 52

# The ladder climbs 1 to 10 and falls back to 1 over 19 hands.
expect List.map(List.map(seq(19), |i| i + 1), hand_size) == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]

# The first deal: one card each, every card distinct, the up-card dealt to
# nobody, the commitment matches, the same seed gives the same deal, and the
# seat left of the dealer bids first.
expect {
    m = init(7)
    all = List.fold(m.hands, [], |acc, h| List.concat(acc, h))
    List.len(m.hands) == 4
    and List.all(m.hands, |h| List.len(h) == 1)
    and distinct(List.append(all, m.up_card)) == 5
    and m.up_card == (List.get(m.deck, 4) ?? 52)
    and m.commit == commitment(1, m.deck)
    and snapshot(init(7)) == snapshot(m)
    and m.phase == "bid"
    and m.turn == 1
    and Str.starts_with(m.last_msg, "DEAL hand 1 cards 1 trump ")
    and Str.ends_with(m.last_msg, "dealer p1 BID p2")
}

# Seats: 3 to 5 before the first bid, refused after it; five seats at the
# top of the ladder hold 50 cards and still leave an up-card.
expect {
    m0 = init(7)
    three = run(m0, ["seats 3"])
    five = run(m0, ["seats 5"])
    ten = deal({ ..five, hand_no: 9 })
    held = List.fold(ten.hands, [], |acc, h| List.concat(acc, h))
    three.seats == 3 and List.len(three.hands) == 3 and Str.starts_with(three.last_msg, "SEATS 3 DEAL")
    and run(m0, ["seats 6"]).last_msg == "ERROR: seats_must_be_3_to_5"
    and run(m0, ["seats 2"]).last_msg == "ERROR: seats_must_be_3_to_5"
    and run(m0, ["as p2", "bid 0", "seats 3"]).last_msg == "ERROR: seats_fixed_once_bidding_starts"
    and List.all(ten.hands, |h| List.len(h) == 10)
    and distinct(List.append(held, ten.up_card)) == 51
    and run(three, ["as p4"]).last_msg == "ERROR: invalid_viewer"
    and run(five, ["as p5"]).last_msg == "VIEWER p5"
}

# Projections: a seat sees its own hand and nobody else's; a spectator sees
# none; records carry the up-card but no card of any hand.
expect {
    m = deal({ ..init(7), hand_no: 4, journal: [] })
    p1_hand = deck_text(hand_of(m, 0))
    p2_cards = hand_of(m, 1)
    as_p1 = Str.join_with(projection(m, "p1"), "\n")
    as_spec = Str.join_with(projection(m, "spectator"), "\n")
    rec = records(m)
    shows = |text, cards| List.any(cards, |c| Str.contains(text, " ${card_name(c)}"))
    Str.contains(as_p1, "spades:")
    and !(shows(as_p1, p2_cards))
    and !Str.contains(as_spec, "spades:")
    and Str.contains(as_spec, "cards held: p1=5 p2=5 p3=5 p4=5")
    and Str.contains(as_spec, "up-card ${card_name(m.up_card)}")
    and Str.contains(rec, card_name(m.up_card))
    and !(shows(rec, List.concat(hand_of(m, 0), p2_cards)))
    and !Str.contains(rec, p1_hand)
    and !Str.contains(stdio_view(run(m, ["as spectator"])), "spades:")
}

# Bidding goes in turn, refuses bids above the hand size and spectators,
# and then play starts with the seat left of the dealer.
expect {
    m0 = deal({ ..init(7), hand_no: 2 })
    m1 = run(m0, ["as p1", "bid 1"])
    m2 = run(m0, ["as p4", "bid 4"])
    m3 = run(m0, ["as spectator", "bid 1"])
    m4 = run(m0, ["as p4", "bid 2", "as p1", "bid 0", "as p2", "bid 1", "as p3", "bid 3"])
    m1.last_msg == "ERROR: not_your_turn p4"
    and m2.last_msg == "ERROR: bid_must_be_0_to_3"
    and m3.last_msg == "ERROR: spectator_cannot_act"
    and m4.phase == "play"
    and m4.bids == [0, 1, 3, 2]
    and m4.turn == 3
    and m4.last_msg == "BID p3 3 total 6 of 3 PLAY p4 leads"
    and Str.contains(Str.join_with(projection(m4, "spectator"), "\n"), "bids: p1=0 p2=1 p3=3 p4=2")
    and run(m4, ["as p1", "bid 1"]).last_msg == "ERROR: not_bidding"
}

# Any card may be led, trump included; a seat that can follow suit must.
expect {
    base = bid_all(deal({ ..init(7), hand_no: 1 }), "0")
    hand = [parse_card("3S"), parse_card("5C")]
    m = { ..base, hands: put_at(base.hands, 0, hand), trick: [], turn: 0, viewer: "p1" }
    led_club = { ..m, trick: [{ seat: 3, card: parse_card("9C") }] }
    illegal(m, 0, parse_card("3S")) == ""
    and illegal(m, 0, parse_card("4S")) == "not_in_hand"
    and illegal(led_club, 0, parse_card("3S")) == "must_follow_suit"
    and illegal(led_club, 0, parse_card("5C")) == ""
}

# Trump wins: the lowest trump beats the led suit's ace, an off-suit card
# never wins, and with no trump played the led suit's highest card wins.
expect {
    hearts = 3
    trick = [
        { seat: 0, card: parse_card("KS") },
        { seat: 1, card: parse_card("AS") },
        { seat: 2, card: parse_card("2H") },
        { seat: 3, card: parse_card("AD") },
    ]
    no_trump = [
        { seat: 0, card: parse_card("KS") },
        { seat: 1, card: parse_card("AD") },
        { seat: 2, card: parse_card("3S") },
        { seat: 3, card: parse_card("AC") },
    ]
    two_trumps = List.append(List.take_first(trick, 3), { seat: 3, card: parse_card("5H") })
    trick_winner(trick, hearts).seat == 2 and trick_winner(no_trump, hearts).seat == 0 and trick_winner(two_trumps, hearts).seat == 3
}

# Scoring: exactly the bid scores 10 plus the bid, zero included; anything
# else scores nothing.
expect hand_points(0, 0) == 10 and hand_points(3, 3) == 13 and hand_points(3, 2) == 0 and hand_points(0, 1) == 0

# A whole first hand: one trick, the reveal checks the commitment, each
# seat that bid 0 and took nothing scores 10, the trick taker scores 0, and
# hand 2 deals two cards with p2 as dealer.
expect {
    m = play_hand(init(7))
    journal = Str.join_with(m.journal, "\n")
    m.hand_no == 2
    and m.phase == "bid"
    and m.turn == 2
    and Str.contains(journal, "hand 1 reveal deck ")
    and Str.contains(journal, "commitment ok")
    and Str.contains(journal, "hand 1 reveal p1 dealt ")
    and Str.contains(m.last_msg, "DEAL hand 2 cards 2 ")
    and Str.ends_with(m.last_msg, "dealer p2 BID p3")
    and List.all(m.hands, |h| List.len(h) == 2)
    and List.fold(m.scores, 0, |acc, s| acc + s) == 30
    and List.len(List.keep_if(m.scores, |s| s == 0)) == 1
}

# The match ends after hand 19 with the top score; a tie is shared.
expect {
    base = bid_all(deal({ ..init(7), hand_no: 18 }), "0")
    last = { ..base, scores: [120, 90, 120, 60], won: [0, 0, 1, 0], tricks: 1 }
    solo = end_hand(last)
    tie = end_hand({ ..last, scores: [110, 90, 120, 60] })
    rec = records(tie)
    solo.phase == "over" and solo.winners == [0] and Str.starts_with(solo.last_msg, "OVER p1 won p1=130")
    and tie.phase == "over" and tie.winners == [0, 2] and Str.starts_with(tie.last_msg, "OVER p1 p3 tied")
    and Str.contains(rec, "p1 p3") and !Str.contains(rec, "in_progress")
    and run(tie, ["as p1", "bid 0"]).last_msg == "ERROR: not_bidding"
}

# Every step of a scripted game survives snapshot and restore, and a
# restored game finishes the same as the uninterrupted one.
expect {
    script = ["seats 3", "as p2", "bid 1", "as p3", "bid 0", "as p1", "bid 0"]
    states = List.fold(script, [run(init(9), ["help"])], |acc, line| List.append(acc, update(List.last(acc) ?? init(0), 1, line)))
    whole = play_hand(autoplay(List.last(states) ?? init(0), 3))
    halfway = play_hand(autoplay(restore(snapshot(List.last(states) ?? init(0))), 3))
    List.all(states, |s| snapshot(restore(snapshot(s))) == snapshot(s))
    and whole.hand_no == 3
    and snapshot(whole) == snapshot(halfway)
}

# Snapshot and restore keep a game mid-trick; a snapshot that moves a card
# to a seat it was not dealt to, or adds a winner mid-hand, is refused.
expect {
    m = autoplay(bid_all(deal({ ..init(11), hand_no: 5 }), "1"), 6)
    back = restore(snapshot(m))
    stolen = snapshot({ ..m, hands: put_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    early = snapshot({ ..m, winners: [0] })
    m.phase == "play"
    and List.len(m.trick) == 2
    and snapshot(back) == snapshot(m)
    and snapshot(restore(stolen)) == snapshot(init(0))
    and snapshot(restore(early)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}
