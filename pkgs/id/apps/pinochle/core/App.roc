import lib.RocNum
import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import primitives.Cohort

## pinochle: four-seat partnership Pinochle with the 48-card pinochle deck,
## an auction, meld scoring, twelve tricks with trump and counters, played
## to 150 with per-viewer hands.
##
## Pure and deterministic: each hand's deck is shuffled from the match seed
## and the hand number, never from a clock, so the same commands give the
## same game on every platform.
##
## - The deck holds two of every nine, jack, queen, king, ten and ace in the
##   four suits. The ten ranks between the king and the ace.
## - Seats `p1` and `p3` play against `p2` and `p4`. Each gets twelve cards.
##   The deal moves one seat on each hand, starting with `p1`.
## - The auction starts left of the dealer. A bid is at least 20 and higher
##   than the bid before it. A seat that passes is out of the auction, which
##   ends when one bid is left standing. When all four pass the dealer is
##   held to 20.
## - The winner of the auction names trump, every seat shows its meld, and
##   the winner leads the first trick.
## - Meld: a run in trump (ace, ten, king, queen, jack) 15, a double run 150,
##   a royal marriage (king and queen of trump) 4, another marriage 2, each
##   nine of trump 1, aces around 10 (both of each 100), kings around 8 (80),
##   queens around 6 (60), jacks around 4 (40), pinochle (queen of spades
##   and jack of diamonds) 4, double pinochle 30.
## - Play: follow suit and beat the best card of the suit led when you can;
##   with no card of that suit, trump, and beat the best trump when you can;
##   otherwise play anything. Of two equal cards the first one wins.
## - Every ace, ten and king taken is a counter worth 1, and the last trick
##   is worth 1 more. A side's meld counts only when it takes a trick.
## - The side that won the auction scores its meld and counters if together
##   they reach the bid, and loses the bid if not. The other side scores its
##   meld and counters.
## - A side at 150 or more wins. When both reach it on the same hand, the
##   side that won the auction wins.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; a spectator sees no hand. Bids, melds, tricks
##   and scores are public. Records name no card still held.

Play : { seat : U64, card : U64 }

Model : {
    difficulty : Str,
    seed : U64,
    hand_no : U64,
    hands : List(List(U64)),
    phase : Str,
    turn : U64,
    high_bid : U64,
    bidder : U64,
    passed : List(Bool),
    trump : U64,
    melds : List(U64),
    meld_text : List(Str),
    trick : List(Play),
    last_trick : List(Play),
    played : List(U64),
    tricks_won : List(U64),
    counters : List(U64),
    scores : List(I64),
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
seat_names = ["p1", "p2", "p3", "p4"]

seats : U64
seats = 4

game_target : I64
game_target = 150

min_bid : U64
min_bid = 20

max_bid : U64
max_bid = 200

max_journal : U64
max_journal = 200

max_moves : U64
max_moves = 20000

## No seat, no suit, no side.
none : U64
none = 99

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        difficulty: "normal",
        seed: seed,
        hand_no: 0,
        hands: [],
        phase: "bid",
        turn: 0,
        high_bid: 0,
        bidder: none,
        passed: [],
        trump: none,
        melds: [],
        meld_text: [],
        trick: [],
        last_trick: [],
        played: [],
        tricks_won: [],
        counters: [],
        scores: [0, 0],
        winner: none,
        viewer: viewer,
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Cards -----------------------------------------------------------------------

## A card is `suit * 6 + rank`: suits clubs, diamonds, spades, hearts, and
## ranks nine, jack, queen, king, ten, ace. The deck holds each card twice.
suit : U64 -> U64
suit = |value| value / 6

rank : U64 -> U64
rank = |value| value % 6

card : U64, U64 -> U64
card = |st, rk| st * 6 + rk

rank_chars : List(U8)
rank_chars = Str.to_utf8("9JQKTA")

suit_chars : List(U8)
suit_chars = Str.to_utf8("CDSH")

card_name : U64 -> Str
card_name = |c| RocText.text_of([List.get(rank_chars, rank(c)) ?? 63, List.get(suit_chars, suit(c)) ?? 63])

suit_word : U64 -> Str
suit_word = |st| if st == 0 { "clubs" } else if st == 1 { "diamonds" } else if st == 2 { "spades" } else if st == 3 { "hearts" } else { "none" }

## `QS`, `10h`, `th`: a rank then a suit, either case. 24 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    len = List.len(bytes)
    suit_byte = List.last(bytes) ?? 0
    rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
    st = index_of(suit_chars, suit_byte)
    rk = if rank_bytes == [49, 48] { 4 } else if List.len(rank_bytes) == 1 { index_of(rank_chars, List.first(rank_bytes) ?? 0) } else { 6 }
    if st < 4 and rk < 6 { card(st, rk) } else { 24 }
}

## `S`, `spades`, `hearts`: a suit. `none` when it is not one.
parse_suit : Str -> U64
parse_suit = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    first = List.first(bytes) ?? 0
    st = index_of(suit_chars, first)
    word = RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
    if List.len(bytes) == 1 and st < 4 { st } else if st < 4 and word == suit_word(st) { st } else { none }
}

index_of : List(U8), U8 -> U64
index_of = |bytes, b| List.fold(RocList.indices(List.len(bytes)), List.len(bytes), |found, i| if found == List.len(bytes) and (List.get(bytes, i) ?? 0) == b { i } else { found })

## Cards in suit and rank order, duplicates kept.
sort_cards : List(U64) -> List(U64)
sort_cards = |hand| List.fold(RocList.indices(24), [], |acc, c| List.concat(acc, List.keep_if(hand, |x| x == c)))

count_of : List(U64), U64 -> U64
count_of = |hand, c| List.len(List.keep_if(hand, |x| x == c))

## The list without one copy of `c`.
remove_one : List(U64), U64 -> List(U64)
remove_one = |hand, c| {
    done = List.fold(hand, { gone: Bool.False, out: [] }, |acc, x| if !(acc.gone) and x == c { { gone: Bool.True, out: acc.out } } else { { gone: acc.gone, out: List.append(acc.out, x) } })
    done.out
}

## Aces, tens and kings.
is_counter : U64 -> Bool
is_counter = |c| rank(c) >= 3

deck : List(U64)
deck = List.concat(RocList.indices(24), RocList.indices(24))

shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_order(deck, Rng.step(seed * 2654435761 + hand_no * 40503 + 1234)).deck

hand_text : List(U64) -> Str
hand_text = |hand| if List.is_empty(hand) { "(empty)" } else { Str.join_with(List.map(hand, card_name), " ") }

# --- Meld ------------------------------------------------------------------------

## How many complete sets of rank `rk` across all four suits.
around : List(U64), U64 -> U64
around = |hand, rk| List.fold(RocList.indices(4), 2, |acc, st| RocNum.min_u64(acc, count_of(hand, card(st, rk))))

## Points for none, one or two of a meld.
tiered : U64, U64, U64 -> U64
tiered = |n, single, double| if n >= 2 { double } else if n == 1 { single } else { 0 }

## A hand's meld with `trump`: its points and the names of its parts.
meld_of : List(U64), U64 -> { points : U64, parts : List(Str) }
meld_of = |hand, trump| {
    cnt = |st, rk| count_of(hand, card(st, rk))
    runs = if trump < 4 { List.fold([1, 2, 3, 4], cnt(trump, 5), |acc, rk| RocNum.min_u64(acc, cnt(trump, rk))) } else { 0 }
    royal = if trump < 4 { RocNum.min_u64(cnt(trump, 3), cnt(trump, 2)) - runs } else { 0 }
    dix = if trump < 4 { cnt(trump, 0) } else { 0 }
    plain = List.fold(RocList.indices(4), 0.U64, |acc, st| if st == trump { acc } else { acc + RocNum.min_u64(cnt(st, 3), cnt(st, 2)) })
    aces = around(hand, 5)
    kings = around(hand, 3)
    queens = around(hand, 2)
    jacks = around(hand, 1)
    pin = RocNum.min_u64(cnt(2, 2), cnt(1, 1))
    items = [
        { n: runs, single: 15, double: 150, name: "run" },
        { n: aces, single: 10, double: 100, name: "aces around" },
        { n: kings, single: 8, double: 80, name: "kings around" },
        { n: queens, single: 6, double: 60, name: "queens around" },
        { n: jacks, single: 4, double: 40, name: "jacks around" },
        { n: pin, single: 4, double: 30, name: "pinochle" },
    ]
    tier_points = List.fold(items, 0.U64, |acc, it| acc + tiered(it.n, it.single, it.double))
    tier_parts = List.keep_if(List.map(items, |it| if it.n >= 2 { "double ${it.name}" } else if it.n == 1 { it.name } else { "" }), |s| s != "")
    counted = [
        { n: royal, each: 4, name: "royal marriage" },
        { n: plain, each: 2, name: "marriage" },
        { n: dix, each: 1, name: "dix" },
    ]
    count_points = List.fold(counted, 0.U64, |acc, it| acc + it.n * it.each)
    count_parts = List.keep_if(List.map(counted, |it| if it.n >= 2 { "${U64.to_str(it.n)} ${it.name}" } else if it.n == 1 { it.name } else { "" }), |s| s != "")
    { points: tier_points + count_points, parts: List.concat(tier_parts, count_parts) }
}

# --- Deal ------------------------------------------------------------------------

dealer_of : U64 -> U64
dealer_of = |hand_no| if hand_no == 0 { 0 } else { (hand_no - 1) % seats }

## Deal the next hand: twelve cards each, and the auction opens left of the
## dealer.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    order = shuffled(model.seed, hand_no)
    dealer = dealer_of(hand_no)
    first = (dealer + 1) % seats
    hands = List.map(RocList.indices(seats), |s| sort_cards(List.sublist(order, { start: s * 12, len: 12 })))
    base = {
        ..model,
        hand_no: hand_no,
        hands: hands,
        phase: "bid",
        turn: first,
        high_bid: 0,
        bidder: none,
        passed: List.repeat(Bool.False, seats),
        trump: none,
        melds: List.repeat(0, seats),
        meld_text: List.repeat("", seats),
        trick: [],
        last_trick: [],
        played: [],
        tricks_won: List.repeat(0, seats),
        counters: [0, 0],
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(dealer)}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} dealer ${seat_name(dealer)} TURN ${seat_name(first)} bid" }
}

# --- Command dispatch --------------------------------------------------------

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
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "reset" {
        init(model.seed)
    } else {
        next = match cmd.command {
            "" => model
            "as" => handle_as(model, arg(cmd.args, 0))
            "bid" => act(model, acting_seat(model), "bid ${arg(cmd.args, 0)}")
            "pass" => act(model, acting_seat(model), "pass")
            "trump" => act(model, acting_seat(model), "trump ${arg(cmd.args, 0)}")
            "play" => act(model, acting_seat(model), "play ${arg(cmd.args, 0)}")
            "new" => handle_new(model, arg(cmd.args, 0))
            "help" => { ..model, last_msg: help_text }
            "usage" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE pinochle" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
        if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
    }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|p3|p4|spectator | bid <points> | pass | trump <suit> | play <card> | new <seed> | reset | help | usage | quit. Cards are rank then suit: AS, 10H or TH, 9C; suits C D S H"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < seats or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, text| {
    seed = RocText.digits_u64_or(text, 12, 0)
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(seed % 1000000007, model.viewer)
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
            "bid" => do_bid(model, seat, arg(words, 1))
            "pass" => do_pass(model, seat)
            "trump" => do_trump(model, seat, arg(words, 1))
            "play" => do_play(model, seat, arg(words, 1))
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, "${seat_name(seat)} ${Str.join_with(words, " ")}") }
        }
    }
}

# --- Auction -------------------------------------------------------------------

## The next seat after `seat` that is still in the auction.
next_bidder : Model, U64 -> U64
next_bidder = |model, seat| List.fold([1, 2, 3], none, |found, k| {
    s = (seat + k) % seats
    if found == none and !(bool_at(model.passed, s)) { s } else { found }
})

do_bid : Model, U64, Str -> Model
do_bid = |model, seat, text| {
    amount = RocText.digits_u64_or(text, 12, 0)
    floor = if model.high_bid == 0 { min_bid } else { model.high_bid + 1 }
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else if amount == 0 {
        fail(model, "invalid_bid")
    } else if amount < floor {
        fail(model, "bid_too_low")
    } else if amount > max_bid {
        fail(model, "bid_too_high")
    } else {
        bid = log({ ..model, high_bid: amount, bidder: seat }, "${seat_name(seat)} bids ${U64.to_str(amount)}")
        settle_auction(bid, seat, "BID ${seat_name(seat)} ${U64.to_str(amount)}")
    }
}

do_pass : Model, U64 -> Model
do_pass = |model, seat| {
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else {
        out = log({ ..model, passed: RocList.replace_at(model.passed, seat, Bool.True) }, "${seat_name(seat)} passes")
        settle_auction(out, seat, "PASS ${seat_name(seat)}")
    }
}

## After a bid or a pass: the auction goes on, or ends with one bid left,
## or holds the dealer to the lowest bid when every seat has passed.
settle_auction : Model, U64, Str -> Model
settle_auction = |model, seat, said| {
    left = List.keep_if(RocList.indices(seats), |s| !(bool_at(model.passed, s)))
    if List.is_empty(left) {
        dealer = dealer_of(model.hand_no)
        held = log({ ..model, high_bid: min_bid, bidder: dealer, phase: "trump", turn: dealer }, "all pass; ${seat_name(dealer)} is held to ${U64.to_str(min_bid)}")
        { ..held, last_msg: "${said} AUCTION ${seat_name(dealer)} ${U64.to_str(min_bid)} names trump" }
    } else if List.len(left) == 1 and model.high_bid > 0 and model.bidder == (List.first(left) ?? none) {
        won = log({ ..model, phase: "trump", turn: model.bidder }, "${seat_name(model.bidder)} wins the auction at ${U64.to_str(model.high_bid)}")
        { ..won, last_msg: "${said} AUCTION ${seat_name(model.bidder)} ${U64.to_str(model.high_bid)} names trump" }
    } else {
        nxt = next_bidder(model, seat)
        { ..model, turn: nxt, last_msg: "${said} TURN ${seat_name(nxt)}" }
    }
}

do_trump : Model, U64, Str -> Model
do_trump = |model, seat, text| {
    st = parse_suit(text)
    if model.phase != "trump" {
        fail(model, "not_naming_trump")
    } else if st == none {
        fail(model, "unknown_suit")
    } else {
        found = List.map(RocList.indices(seats), |s| meld_of(hand_of(model, s), st))
        text_of = |m| if List.is_empty(m.parts) { "no meld" } else { "${Str.join_with(m.parts, ", ")} = ${U64.to_str(m.points)}" }
        named = log({ ..model, trump: st, phase: "play", turn: seat, melds: List.map(found, |m| m.points), meld_text: List.map(found, text_of) }, "${seat_name(seat)} names ${suit_word(st)} trump")
        shown = List.fold(RocList.indices(seats), named, |m, s| log(m, "${seat_name(s)} melds ${U64.to_str(at(m.melds, s))}"))
        { ..shown, last_msg: "TRUMP ${suit_word(st)} MELD ${melds_text(shown)} TURN ${seat_name(seat)} leads" }
    }
}

melds_text : Model -> Str
melds_text = |model| Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${U64.to_str(at(model.melds, s))}"), " ")

# --- Tricks ----------------------------------------------------------------------

## The play that takes a trick: the first highest trump, or else the first
## highest card of the suit led.
trick_winner : List(Play), U64 -> Play
trick_winner = |trick, trump| {
    lead = List.first(trick) ?? { seat: 0, card: 0 }
    List.fold(trick, lead, |best, p| {
        if suit(p.card) == trump and suit(best.card) != trump {
            p
        } else if suit(p.card) == suit(best.card) and rank(p.card) > rank(best.card) {
            p
        } else {
            best
        }
    })
}

## The cards `seat` may play now: follow and beat the best of the suit led
## when possible, else trump and beat the best trump when possible.
legal_cards : Model, U64 -> List(U64)
legal_cards = |model, seat| {
    hand = hand_of(model, seat)
    match List.first(model.trick) {
        Err(_) => hand
        Ok(lead) => {
            led = suit(lead.card)
            best = trick_winner(model.trick, model.trump).card
            follow = List.keep_if(hand, |c| suit(c) == led)
            trumps = List.keep_if(hand, |c| suit(c) == model.trump)
            if !(List.is_empty(follow)) {
                higher = List.keep_if(follow, |c| rank(c) > rank(best))
                if suit(best) == led and !(List.is_empty(higher)) { higher } else { follow }
            } else if !(List.is_empty(trumps)) {
                higher = List.keep_if(trumps, |c| rank(c) > rank(best))
                if suit(best) == model.trump and !(List.is_empty(higher)) { higher } else { trumps }
            } else {
                hand
            }
        }
    }
}

do_play : Model, U64, Str -> Model
do_play = |model, seat, text| {
    c = parse_card(text)
    hand = hand_of(model, seat)
    if model.phase != "play" {
        fail(model, "not_playing")
    } else if c >= 24 {
        fail(model, "unknown_card")
    } else if !(List.contains(hand, c)) {
        fail(model, "not_in_hand")
    } else if !(List.contains(legal_cards(model, seat), c)) {
        fail(model, "must_follow_or_beat")
    } else {
        placed = { ..model, hands: RocList.replace_at(model.hands, seat, remove_one(hand, c)), trick: List.append(model.trick, { seat: seat, card: c }), played: List.append(model.played, c) }
        if List.len(placed.trick) == seats {
            finish_trick(placed, "PLAY ${seat_name(seat)} ${card_name(c)}")
        } else {
            nxt = (seat + 1) % seats
            { ..placed, turn: nxt, last_msg: "PLAY ${seat_name(seat)} ${card_name(c)} TURN ${seat_name(nxt)}" }
        }
    }
}

finish_trick : Model, Str -> Model
finish_trick = |model, said| {
    winner = trick_winner(model.trick, model.trump).seat
    team = winner % 2
    last = List.all(model.hands, |h| List.is_empty(h))
    bonus = if last { 1 } else { 0 }
    taken = List.len(List.keep_if(model.trick, |p| is_counter(p.card))) + bonus
    number = List.fold(model.tricks_won, 0.U64, |a, b| a + b) + 1
    after = log(
        {
            ..model,
            trick: [],
            last_trick: model.trick,
            tricks_won: RocList.replace_at(model.tricks_won, winner, at(model.tricks_won, winner) + 1),
            counters: RocList.replace_at(model.counters, team, at(model.counters, team) + taken),
            turn: winner,
        },
        "trick ${U64.to_str(number)} to ${seat_name(winner)}, ${U64.to_str(taken)} counters",
    )
    if last {
        end_hand(after)
    } else {
        { ..after, last_msg: "${said} TRICK ${U64.to_str(number)} ${seat_name(winner)} TURN ${seat_name(winner)} leads" }
    }
}

# --- Scoring -------------------------------------------------------------------

team_name : U64 -> Str
team_name = |team| if team == 0 { "p1+p3" } else if team == 1 { "p2+p4" } else { "none" }

## What a side earned this hand: its meld when it took a trick, and its
## counters.
earned : Model, U64 -> U64
earned = |model, team| {
    tricks = at(model.tricks_won, team) + at(model.tricks_won, team + 2)
    meld = at(model.melds, team) + at(model.melds, team + 2)
    (if tricks > 0 { meld } else { 0 }) + at(model.counters, team)
}

i_at : List(I64), U64 -> I64
i_at = |list, idx| List.get(list, idx) ?? 0

## Score the hand, then deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    bid_team = model.bidder % 2
    gains = List.map(RocList.indices(2), |t| {
        got = earned(model, t)
        if t == bid_team and got < model.high_bid { 0 - model.high_bid.to_i64_wrap() } else { got.to_i64_wrap() }
    })
    scores = List.map_with_index(model.scores, |s, i| s + i_at(gains, i))
    made = if earned(model, bid_team) >= model.high_bid { "made" } else { "went set on" }
    scored = log({ ..model, scores: scores }, "hand ${U64.to_str(model.hand_no)}: ${team_name(bid_team)} ${made} ${U64.to_str(model.high_bid)}; ${scores_text(scores)}")
    reached = List.keep_if(RocList.indices(2), |t| i_at(scores, t) >= game_target)
    if List.is_empty(reached) {
        dealt = deal(scored)
        { ..dealt, last_msg: "HAND ${U64.to_str(model.hand_no)} ${team_name(bid_team)} ${made} ${U64.to_str(model.high_bid)} ${scores_text(scores)} ${dealt.last_msg}" }
    } else {
        winner = if List.contains(reached, bid_team) { bid_team } else { List.first(reached) ?? 0 }
        done = log({ ..scored, phase: "done", winner: winner }, "game over: ${team_name(winner)} wins")
        { ..done, last_msg: "GAME ${team_name(winner)} wins ${scores_text(scores)}" }
    }
}

scores_text : List(I64) -> Str
scores_text = |scores| "p1+p3=${I64.to_str(i_at(scores, 0))} p2+p4=${I64.to_str(i_at(scores, 1))}"

# --- Projection ----------------------------------------------------------------

plays_text : List(Play) -> Str
plays_text = |plays| if List.is_empty(plays) { "(none)" } else { Str.join_with(List.map(plays, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }

auction_text : Model -> Str
auction_text = |model| {
    out = List.keep_if(RocList.indices(seats), |s| bool_at(model.passed, s))
    passed = if List.is_empty(out) { "" } else { ", passed: ${Str.join_with(List.map(out, seat_name), " ")}" }
    if model.high_bid == 0 { "no bid yet${passed}" } else { "high bid ${U64.to_str(model.high_bid)} by ${seat_name(model.bidder)}${passed}" }
}

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    melds = if model.trump < 4 {
        List.map(RocList.indices(seats), |s| {
            said = List.get(model.meld_text, s) ?? ""
            "meld ${seat_name(s)}: ${said}"
        })
    } else {
        []
    }
    taken = Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${U64.to_str(at(model.tricks_won, s))}"), " ")
    public = List.concat(
        [
            "scores: ${scores_text(model.scores)} (game ${I64.to_str(game_target)})",
            "hand ${U64.to_str(model.hand_no)}, dealer ${seat_name(dealer_of(model.hand_no))}",
            "auction: ${auction_text(model)}",
            "trump: ${suit_word(model.trump)}",
            "trick: ${plays_text(model.trick)}",
            "last trick: ${plays_text(model.last_trick)}",
            "tricks taken: ${taken}",
            "counters: p1+p3=${U64.to_str(at(model.counters, 0))} p2+p4=${U64.to_str(at(model.counters, 1))}",
        ],
        melds,
    )
    if idx >= seats {
        public
    } else {
        prompt = if model.phase == "done" {
            []
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.phase == "bid" {
            ["your turn: bid <points> or pass"]
        } else if model.phase == "trump" {
            ["your turn: trump <suit>"]
        } else {
            ["your turn: play one of ${hand_text(legal_cards(model, idx))}"]
        }
        List.concat(List.concat(["your hand: ${hand_text(hand_of(model, idx))}"], prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "done" { "winner=${team_name(model.winner)}" } else { "turn=${seat_name(model.turn)}" }
    "PINOCHLE viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} ${scores_text(model.scores)}"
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
        Ui.page("Pinochle", [
            Ui.heading(1, "Pinochle as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("pinochle", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Pinochle", root, [
        Ui.action("pass", "pass", "Pass"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("reset", "reset", "Reset match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: the auction, trump, melds, the cards of
## the trick in play and the last one, counts, scores and the journal. No
## card still in a hand appears.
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("pinochle") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.hand_no))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "auction", value: RocJson.String(auction_text(model)) },
    { key: "trump", value: RocJson.String(suit_word(model.trump)) },
    { key: "melds", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(at(model.melds, s)))) },
    { key: "trick", value: RocJson.String(plays_text(model.trick)) },
    { key: "last_trick", value: RocJson.String(plays_text(model.last_trick)) },
    { key: "tricks_taken", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(at(model.tricks_won, s)))) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "counters", value: RocJson.Array(List.map(RocList.indices(2), |t| num(at(model.counters, t)))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("pinochle") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(seat_names) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { team_name(model.winner) } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every hand is always the one the seed dealt and no snapshot can move a
## card. A move list that does not replay is refused.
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
    { key: "v", value: RocJson.String("PINOCHLE-1") },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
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
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "PINOCHLE-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(seat_index(viewer) < seats or viewer == "spectator") {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: RocJson.get_string_or(obj, "last_msg", "") }
                }
            }
        }
}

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

bool_at : List(Bool), U64 -> Bool
bool_at = |list, idx| List.get(list, idx) ?? Bool.False

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

cards : Str -> List(U64)
cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 24)
}

points : Str, U64 -> U64
points = |text, trump| meld_of(cards(text), trump).points

## A hand in play at a chosen moment: hands, trump, the trick so far.
playing : List(Str), U64, List(Play) -> Model
playing = |hand_texts, trump, trick| {
    m = init(7)
    { ..m, phase: "play", hands: List.map(hand_texts, |h| sort_cards(cards(h))), trump: trump, trick: trick, turn: List.len(trick) % seats, bidder: 0, high_bid: 50 }
}

## The bid a simple player would go to: its best meld plus 20.
bot_cap : List(U64) -> U64
bot_cap = |hand| List.fold(RocList.indices(4), 0.U64, |best, st| if meld_of(hand, st).points + 20 > best { meld_of(hand, st).points + 20 } else { best })

## Its longest suit.
bot_suit : List(U64) -> U64
bot_suit = |hand| List.fold(RocList.indices(4), 0.U64, |best, st| if List.len(List.keep_if(hand, |c| suit(c) == st)) > List.len(List.keep_if(hand, |c| suit(c) == best)) { st } else { best })

## One move by the seat on turn.
bot_step : Model -> Model
bot_step = |m| {
    s = m.turn
    who = seat_name(s)
    hand = hand_of(m, s)
    if m.phase == "done" {
        m
    } else if m.phase == "bid" {
        floor = if m.high_bid == 0 { min_bid } else { m.high_bid + 1 }
        if floor <= bot_cap(hand) and (m.bidder == none or m.bidder % 2 != s % 2) { run(m, ["as ${who}", "bid ${U64.to_str(floor)}"]) } else { run(m, ["as ${who}", "pass"]) }
    } else if m.phase == "trump" {
        run(m, ["as ${who}", "trump ${suit_word(bot_suit(hand))}"])
    } else {
        run(m, ["as ${who}", "play ${card_name(List.first(legal_cards(m, s)) ?? 0)}"])
    }
}

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| bot_step(m))

## The two-character card names that stand alone in a text.
card_tokens : Str -> List(U64)
card_tokens = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if (b >= 48 and b <= 57) or (b >= 65 and b <= 90) { b } else { 32 })
    words = List.keep_if(Str.split_on(RocText.text_of(bytes), " "), |w| List.len(Str.to_utf8(w)) == 2)
    List.keep_if(List.map(words, parse_card), |c| c < 24)
}

## Hidden cards: every card the records name has been played this hand.
hides_hands : Model -> Bool
hides_hands = |model| List.all(card_tokens(records(model)), |c| List.contains(model.played, c))

# Cards: names round-trip, the deck has every card twice.
expect List.all(RocList.indices(24), |c| parse_card(card_name(c)) == c) and parse_card("10s") == parse_card("TS") and parse_card("1S") == 24
expect List.len(deck) == 48 and List.all(RocList.indices(24), |c| count_of(deck, c) == 2)
expect parse_suit("S") == 2 and parse_suit("hearts") == 3 and parse_suit("Clubs") == 0 and parse_suit("x") == none
expect remove_one(cards("AS AS KD"), parse_card("AS")) == cards("AS KD") and sort_cards(cards("AH 9C AH")) == cards("9C AH AH")

# Meld.
expect points("AH TH KH QH JH", 3) == 15 and points("AH TH KH QH JH KH QH", 3) == 19 and points("AH AH TH TH KH KH QH QH JH JH", 3) == 150
expect points("KC QC 9H 9H", 3) == 4 and points("KH QH", 3) == 4 and points("KH QH", 0) == 2
expect points("AC AD AS AH", 0) == 10 and points("AC AD AS AH AC AD AS AH", 0) == 100 and points("KC KD KS KH QS JD", 1) == 14
expect points("QS JD QS JD", 0) == 30 and points("JC JD JS JH", 0) == 4 and points("QC QD QS QH", 0) == 6
expect meld_of(cards("AH TH KH QH JH 9H"), 3).parts == ["run", "dix"] and meld_of(cards("9C"), 3).parts == []

# A deal: twelve cards each, every card twice, the same seed deals the
# same cards, and the seat left of the dealer opens the auction.
expect {
    m = init(42)
    every = List.fold(m.hands, [], |acc, h| List.concat(acc, h))
    List.all(m.hands, |h| List.len(h) == 12) and sort_cards(every) == sort_cards(deck)
    and m.turn == 1 and m.phase == "bid" and init(42).hands == m.hands and init(43).hands != m.hands
}

# The auction: bids rise from 20, passing leaves it, the last bid standing
# names trump.
expect {
    m = init(42)
    low = run(m, ["as p2", "bid 10"])
    first = run(m, ["as p2", "bid 20"])
    under = run(first, ["as p3", "bid 20"])
    won = run(first, ["as p3", "pass", "as p4", "pass", "as p1", "pass"])
    low.last_msg == "ERROR: bid_too_low" and run(m, ["bid 30"]).last_msg == "ERROR: not_your_turn"
    and first.turn == 2 and under.last_msg == "ERROR: bid_too_low" and run(first, ["as p3", "bid 600"]).last_msg == "ERROR: bid_too_high"
    and won.phase == "trump" and won.turn == 1 and won.bidder == 1 and won.high_bid == 20
    and run(won, ["as p2", "play AS"]).last_msg == "ERROR: not_playing"
}

# A passed seat is skipped, and when all four pass the dealer is held to 20.
expect {
    m = init(42)
    skip = run(m, ["as p2", "bid 20", "as p3", "pass", "as p4", "bid 21", "as p1", "pass"])
    held = run(m, ["as p2", "pass", "as p3", "pass", "as p4", "pass", "as p1", "pass"])
    skip.turn == 1 and skip.phase == "bid"
    and held.phase == "trump" and held.bidder == 0 and held.high_bid == 20 and held.turn == 0
}

# Naming trump shows every meld, and the winner leads.
expect {
    m = run(init(42), ["as p2", "bid 20", "as p3", "pass", "as p4", "pass", "as p1", "pass"])
    named = run(m, ["as p2", "trump hearts"])
    named.trump == 3 and named.phase == "play" and named.turn == 1
    and named.melds == List.map(RocList.indices(seats), |s| meld_of(hand_of(m, s), 3).points)
    and run(m, ["as p2", "trump x"]).last_msg == "ERROR: unknown_suit"
    and run(m, ["as p3", "trump S"]).last_msg == "ERROR: not_your_turn"
}

# Play: follow suit and beat the best card when possible, else trump and
# overtrump when possible, else anything.
expect {
    led = [{ seat: 0, card: parse_card("KC") }]
    beat = playing(["", "9C AC TD AS", "", ""], 2, led)
    follow = playing(["", "9C JC TD AS", "", ""], 2, led)
    ruff = playing(["", "9D 9S AS", "", ""], 2, led)
    over = playing(["", "", "9D 9S AS", ""], 2, List.append(led, { seat: 1, card: parse_card("JS") }))
    loose = playing(["", "9D TH", "", ""], 2, led)
    legal_cards(beat, 1) == cards("AC") and legal_cards(follow, 1) == cards("9C JC")
    and legal_cards(ruff, 1) == cards("9S AS") and legal_cards(over, 2) == cards("AS")
    and legal_cards(loose, 1) == cards("9D TH")
    and run(beat, ["as p2", "play 9C"]).last_msg == "ERROR: must_follow_or_beat"
    and run(beat, ["as p2", "play AC"]).turn == 2
}

# Tricks: trump beats the suit led, and of two equal cards the first wins.
expect {
    trick = [{ seat: 0, card: parse_card("AC") }, { seat: 1, card: parse_card("AC") }, { seat: 2, card: parse_card("TC") }, { seat: 3, card: parse_card("9S") }]
    trick_winner(trick, 2).seat == 3 and trick_winner(trick, 3).seat == 0
}

# The last trick scores the hand: the bidding side makes its bid, the other
# side scores its meld only with a trick, and the next hand is dealt.
expect {
    m = playing(["AH", "9C", "9D", "9S"], 3, [])
    base = { ..m, melds: [30, 20, 10, 0], tricks_won: [5, 3, 3, 0], counters: [20, 3] }
    made = run(base, ["as p1", "play AH", "as p2", "play 9C", "as p3", "play 9D", "as p4", "play 9S"])
    set = run({ ..base, high_bid: 70 }, ["as p1", "play AH", "as p2", "play 9C", "as p3", "play 9D", "as p4", "play 9S"])
    shut = run({ ..base, tricks_won: [8, 0, 3, 0] }, ["as p1", "play AH", "as p2", "play 9C", "as p3", "play 9D", "as p4", "play 9S"])
    made.scores == [62, 23] and made.hand_no == 2 and made.phase == "bid" and made.turn == 2
    and set.scores == [-70, 23] and shut.scores == [62, 3]
    and List.any(made.journal, |l| Str.contains(l, "p1+p3 made 50"))
}

# A side at 150 wins; when both reach it the side that won the auction wins.
expect {
    m = playing(["AH", "9C", "9D", "9S"], 3, [])
    base = { ..m, melds: [30, 20, 10, 0], tricks_won: [5, 3, 3, 0], counters: [20, 3] }
    moves = ["as p1", "play AH", "as p2", "play 9C", "as p3", "play 9D", "as p4", "play 9S"]
    won = run({ ..base, scores: [100, 0] }, moves)
    both = run({ ..base, scores: [100, 140] }, moves)
    other = run({ ..base, high_bid: 70, scores: [0, 140] }, moves)
    won.phase == "done" and won.winner == 0 and Str.starts_with(won.last_msg, "GAME p1+p3 wins")
    and both.winner == 0 and both.scores == [162, 163]
    and other.winner == 1 and run(other, ["as p1", "bid 50"]).last_msg == "ERROR: game_over"
}

# A whole match between simple players reaches 150, the hands never show up
# in the records, and snapshot and restore keep the game at every step.
expect {
    first = List.fold(RocList.indices(70), [init(42)], |acc, _| List.append(acc, bot_step(List.last(acc) ?? init(42))))
    List.all(first, |s| snapshot(restore(snapshot(s))) == snapshot(s))
}

expect {
    first = List.fold(RocList.indices(70), [init(42)], |acc, _| List.append(acc, bot_step(List.last(acc) ?? init(42))))
    List.all(first, |s| records(restore(snapshot(s))) == records(s))
}

expect {
    first = List.fold(RocList.indices(70), [init(42)], |acc, _| List.append(acc, bot_step(List.last(acc) ?? init(42))))
    List.all(first, hides_hands)
}

expect {
    last = bot_steps(init(42), 3000)
    last.phase == "done" and (i_at(last.scores, 0) >= game_target or i_at(last.scores, 1) >= game_target)
}

expect {
    last = bot_steps(init(42), 3000)
    snapshot(restore(snapshot(last))) == snapshot(last) and records(restore(snapshot(last))) == records(last)
}

# Restore refuses a move list that does not replay and anything else.
expect {
    m = bot_steps(init(42), 6)
    forged = snapshot({ ..m, moves: RocList.replace_at(m.moves, 0, "p1 bid 50") })
    snapshot(restore(forged)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Commands: help, viewers, new matches and unknown words.
expect {
    m = init(42)
    Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS:")
    and run(m, ["as p5"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and Str.starts_with(run(m, ["new 5"]).last_msg, "NEW match DEAL hand 1")
    and run(m, ["fly"]).last_msg == "ERROR: unknown_command fly"
    and Str.contains(stdio_view(m), "your hand: ")
    and !(Str.contains(stdio_view(run(m, ["as spectator"])), "your hand"))
    and Str.contains(view(m), "Pinochle")
    and run(m, ["usage"]).last_msg == run(m, ["help"]).last_msg
    and Str.contains(run(m, ["help"]).last_msg, "reset")
    and update(run(m, ["as spectator", "pass"]), 1, "reset") == m
    and Str.contains(view(m), "\"reset\"")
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
