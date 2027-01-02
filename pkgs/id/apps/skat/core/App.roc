import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import primitives.Cohort

## skat: three-seat Skat with the 32-card deck, the bidding auction, the
## skat exchange, suit, grand and null contracts, a ramsch round when every
## seat passes, and game-value scoring, with per-viewer hands.
##
## Pure and deterministic: each hand's deck is shuffled from the match seed
## and the hand number, never from a clock, so the same commands give the
## same game on every platform.
##
## - The deck has 7, 8, 9, 10, jack, queen, king and ace in clubs, spades,
##   hearts and diamonds. Each seat gets ten cards and two go to the skat.
##   The deal moves one seat on each hand, starting with `p1`; forehand sits
##   left of the dealer, then middlehand, and the dealer is rearhand.
## - Auction: middlehand bids game values to forehand, who holds or passes;
##   then rearhand bids to the one left. The last seat standing is the
##   soloist at the last value held. With no bid at all, forehand may still
##   open at 18; if it passes too the hand is played as ramsch.
## - The soloist picks up the skat and lays two cards away, or plays a hand
##   game without it, and declares clubs, spades, hearts, diamonds, grand or
##   null.
## - Forehand leads. Follow the suit led, where every jack belongs to trump
##   in suit and grand games; otherwise play anything. Jacks rank clubs,
##   spades, hearts, diamonds above every other trump. In null there is no
##   trump and cards rank 7 8 9 10 jack queen king ace.
## - Aces count 11, tens 10, kings 4, queens 3 and jacks 2. The skat belongs
##   to the soloist. A suit or grand game is won with 61 or more; it is
##   worth its base (clubs 12, spades 11, hearts 10, diamonds 9, grand 24)
##   times the matadors with or against, plus one for the game, one for a
##   hand game, one for schneider (90 or 30 or less) and one for schwarz.
##   Null is won by taking no trick and is worth 23, or 35 as a hand game.
##   A won game scores its value, a lost game twice its value, and a game
##   worth less than the bid is lost at the bid rounded up to its base.
## - Ramsch: jacks are the only trumps, the skat goes to the last trick, and
##   the seat with the most card points loses them.
## - A match is nine hands unless `new` asks for another number. The
##   highest total wins; equal highest totals tie.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand and, as soloist, the skat it picked up; nobody
##   else sees the skat. Records name only cards already played this hand.
##   The matador count is not shown before scoring: it would leak the
##   soloist's top trumps. Each view carries GOAL, DANGER and GRADE
##   lines and a state-aware `Buttons: [cmd] [cmd] ...` row whose every
##   bracket label is a command the parser accepts verbatim in that
##   state for that viewer (move buttons only on the viewer's own turn,
##   so no other seat's cards are ever labelled).
## - Input is case-insensitive and canonicalised (`BID 18`, `play 10h`
##   record as `bid 18`, `play TH`). Empty, unknown, wrong-arity or
##   otherwise invalid input is a loud `ERROR:` and changes no game
##   state at all, steps included.
## - `solo` toggles solo play: the human is `p1` and deterministic CPU
##   seats play `p2` and `p3` automatically through the same move
##   handlers, so their moves are journaled like any other and a snapshot
##   (seed plus moves) replays exactly with the CPU off. A CPU seat
##   decides only from its own hand and public state (the auction, the
##   trick, scores); never from another hand or the skat, unless it is
##   the soloist. Default is hotseat. After the match, `next` starts a
##   new match at seed+1, keeping the mode and match length; `new <seed>`
##   without a length keeps the current length too. CPU seats bid more
##   desperately in the last hands, especially when trailing, and will
##   declare a strong hand game (null or grand) instead of picking up.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    hands_total : U64,
    hand_no : U64,
    hands : List(List(U64)),
    skat : List(U64),
    phase : Str,
    turn : U64,
    bid_value : U64,
    stage : U64,
    asker : U64,
    answerer : U64,
    declarer : U64,
    contract : U64,
    hand_game : Bool,
    matadors : U64,
    trick : List(Play),
    last_trick : List(Play),
    played : List(U64),
    taken : List(List(U64)),
    tricks_won : List(U64),
    scores : List(I64),
    winner : U64,
    viewer : Str,
    solo : Bool,
    moves : List(Str),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    difficulty : Str,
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
seat_names = ["p1", "p2", "p3"]

seats : U64
seats = 3

default_hands : U64
default_hands = 9

max_hands : U64
max_hands = 36

max_journal : U64
max_journal = 200

max_moves : U64
max_moves = 20000

## No seat, no contract.
none : U64
none = 99

## Contracts: 0 diamonds, 1 hearts, 2 spades, 3 clubs, then these.
grand : U64
grand = 4

null_game : U64
null_game = 5

ramsch : U64
ramsch = 6

## Seeds live in 1..1000000006. Any other seed wraps into that range
## (1000000007 becomes 1, never 0), so the seed always matters and a
## snapshot of the match always restores.
canon_seed : U64 -> U64
canon_seed = |seed| if seed == 0 { 1 } else { ((seed - 1) % 1000000006) + 1 }

init : U64 -> Model
init = |seed| new_match(canon_seed(seed), default_hands, "p1", Bool.False)

new_match : U64, U64, Str, Bool -> Model
new_match = |seed, hands_total, viewer, solo| {
    blank = { difficulty: "normal",
        seed: seed,
        hands_total: hands_total,
        hand_no: 0,
        hands: [],
        skat: [],
        phase: "bid",
        turn: 0,
        bid_value: 0,
        stage: 1,
        asker: 0,
        answerer: 0,
        declarer: none,
        contract: none,
        hand_game: Bool.False,
        matadors: 0,
        trick: [],
        last_trick: [],
        played: [],
        taken: [],
        tricks_won: [],
        scores: [0, 0, 0],
        winner: none,
        viewer: viewer,
        solo: solo,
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

## A card is `suit * 8 + rank`: suits diamonds, hearts, spades, clubs, and
## ranks 7, 8, 9, queen, king, 10, ace, jack.
suit : U64 -> U64
suit = |c| c / 8

rank : U64 -> U64
rank = |c| c % 8

card : U64, U64 -> U64
card = |st, rk| st * 8 + rk

is_jack : U64 -> Bool
is_jack = |c| rank(c) == 7

rank_chars : List(U8)
rank_chars = Str.to_utf8("789QKTAJ")

suit_chars : List(U8)
suit_chars = Str.to_utf8("DHSC")

card_name : U64 -> Str
card_name = |c| RocText.text_of([List.get(rank_chars, rank(c)) ?? 63, List.get(suit_chars, suit(c)) ?? 63])

## `JC`, `10h`, `th`: a rank then a suit, either case. 32 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    len = List.len(bytes)
    suit_byte = List.last(bytes) ?? 0
    rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
    st = index_of(suit_chars, suit_byte)
    rk = if rank_bytes == [49, 48] { 5 } else if List.len(rank_bytes) == 1 { index_of(rank_chars, List.first(rank_bytes) ?? 0) } else { 8 }
    if st < 4 and rk < 8 { card(st, rk) } else { 32 }
}

index_of : List(U8), U8 -> U64
index_of = |bytes, b| List.fold(RocList.indices(List.len(bytes)), List.len(bytes), |found, i| if found == List.len(bytes) and (List.get(bytes, i) ?? 0) == b { i } else { found })

sort_cards : List(U64) -> List(U64)
sort_cards = |list| List.keep_if(RocList.indices(32), |c| List.contains(list, c))

card_points : U64 -> U64
card_points = |c| at([0, 0, 0, 3, 4, 10, 11, 2], rank(c))

points_of : List(U64) -> U64
points_of = |list| List.fold(list, 0.U64, |acc, c| acc + card_points(c))

hand_text : List(U64) -> Str
hand_text = |list| if List.is_empty(list) { "(empty)" } else { Str.join_with(List.map(list, card_name), " ") }

shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_order(RocList.indices(32), Rng.step(seed * 2654435761 + hand_no * 40503 + 31)).deck

# --- Contracts -------------------------------------------------------------------

contract_name : U64 -> Str
contract_name = |k| List.get(["diamonds", "hearts", "spades", "clubs", "grand", "null", "ramsch"], k) ?? "none"

parse_contract : Str -> U64
parse_contract = |text| List.fold(RocList.indices(6), none, |found, k| if contract_name(k) == text { k } else { found })

base_value : U64 -> U64
base_value = |k| if k < 4 { 9 + k } else if k == grand { 24 } else { 0 }

is_trump : U64, U64 -> Bool
is_trump = |c, k| if k < 4 { is_jack(c) or suit(c) == k } else if k == grand or k == ramsch { is_jack(c) } else { Bool.False }

## The suit a card follows: 4 for trump.
follows : U64, U64 -> U64
follows = |c, k| if is_trump(c, k) { 4 } else { suit(c) }

## How strong a card is within what it follows.
strength : U64, U64 -> U64
strength = |c, k| {
    if is_trump(c, k) and is_jack(c) {
        100 + suit(c)
    } else if k == null_game {
        at([0, 1, 2, 5, 6, 3, 7, 4], rank(c))
    } else {
        rank(c)
    }
}

## The trumps from the top: the jacks, then the trump suit from the ace.
trump_order : U64 -> List(U64)
trump_order = |k| {
    jacks = [card(3, 7), card(2, 7), card(1, 7), card(0, 7)]
    if k < 4 { List.concat(jacks, List.map([6, 5, 4, 3, 2, 1, 0], |rk| card(k, rk))) } else { jacks }
}

## Matadors with or against: the unbroken run of top trumps held, or
## missing, from the top.
matadors_of : List(U64), U64 -> U64
matadors_of = |cards12, k| {
    order = trump_order(k)
    top = List.contains(cards12, List.first(order) ?? 0)
    run_len = List.fold(order, { n: 0.U64, going: Bool.True }, |acc, c| if acc.going and List.contains(cards12, c) == top { { n: acc.n + 1, going: Bool.True } } else { { n: acc.n, going: Bool.False } })
    run_len.n
}

## A value a seat may bid: any suit, grand or null game value.
is_game_value : U64 -> Bool
is_game_value = |n| n >= 18 and n <= 264 and (n % 9 == 0 or n % 10 == 0 or n % 11 == 0 or n % 12 == 0 or n == 23 or n == 35 or n == 46 or n == 59)

next_value : U64 -> U64
next_value = |n| List.fold(RocList.indices(265), 0, |found, v| if found == 0 and v > n and is_game_value(v) { v } else { found })

# --- Deal ------------------------------------------------------------------------

dealer_of : U64 -> U64
dealer_of = |hand_no| if hand_no == 0 { 0 } else { (hand_no - 1) % seats }

fore : U64 -> U64
fore = |hand_no| (dealer_of(hand_no) + 1) % seats

middle : U64 -> U64
middle = |hand_no| (dealer_of(hand_no) + 2) % seats

## Deal the next hand: ten cards each and two to the skat; middlehand opens
## the auction by bidding to forehand.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    order = shuffled(model.seed, hand_no)
    asker = middle(hand_no)
    base = {
        ..model,
        hand_no: hand_no,
        hands: List.map(RocList.indices(seats), |s| sort_cards(List.sublist(order, { start: s * 10, len: 10 }))),
        skat: List.drop_first(order, 30),
        phase: "bid",
        turn: asker,
        bid_value: 0,
        stage: 1,
        asker: asker,
        answerer: fore(hand_no),
        declarer: none,
        contract: none,
        hand_game: Bool.False,
        matadors: 0,
        trick: [],
        last_trick: [],
        played: [],
        taken: List.repeat([], seats),
        tricks_won: List.repeat(0, seats),
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(dealer_of(hand_no))}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} dealer ${seat_name(dealer_of(hand_no))} TURN ${seat_name(asker)} bid" }
}

# --- Command dispatch --------------------------------------------------------

## Input is canonicalised to lower case before parsing, so `BID 18`,
## `As P2` and `DECLARE Grand` mean what they say. Cards were already
## case-insensitive; recorded moves are canonicalised in `act`.
lower_text : Str -> Str
lower_text = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

known_command : Str -> Bool
known_command = |command| List.any(["as", "solo", "cpu", "next", "bid", "hold", "pass", "pickup", "discard", "declare", "play", "new", "help", "quit"], |c| c == command)

## Exact arity per command: trailing junk is never silently ignored.
arity_ok : Str, List(Str) -> Bool
arity_ok = |command, args| {
    n = List.len(args)
    if command == "as" or command == "bid" or command == "declare" or command == "play" {
        n == 1
    } else if command == "discard" {
        n == 2
    } else if command == "solo" or command == "cpu" {
        n <= 1
    } else if command == "new" {
        n == 1 or n == 2
    } else {
        n == 0
    }
}

## One human move, atomically: in solo play the CPU seats act first if a
## restore left one on turn and answer afterwards, but if the move is
## refused the whole input changes nothing, CPU moves included.
attempt_move : Model, Str -> Model
attempt_move = |model, text| {
    ready = cpu_advance(model)
    moved = after_move(act(ready, acting_seat(ready), text))
    if Str.starts_with(moved.last_msg, "ERROR") { { ..model, last_msg: moved.last_msg } } else { moved }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(lower_text(raw))
    next = if cmd.command == "" {
        { ..model, last_msg: "ERROR: empty_command type help or press a Buttons command" }
    } else if !(known_command(cmd.command)) {
        { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)} type help" }
    } else if !(arity_ok(cmd.command, cmd.args)) {
        { ..model, last_msg: "ERROR: invalid_args ${cmd.command} type help" }
    } else {
        match cmd.command {
            "as" => handle_as(model, arg(cmd.args, 0))
            "solo" => handle_solo(model, arg(cmd.args, 0))
            "cpu" => handle_solo(model, arg(cmd.args, 0))
            "next" => handle_next(model)
            "bid" => attempt_move(model, "bid ${arg(cmd.args, 0)}")
            "hold" => attempt_move(model, "hold")
            "pass" => attempt_move(model, "pass")
            "pickup" => attempt_move(model, "pickup")
            "discard" => attempt_move(model, "discard ${arg(cmd.args, 0)} ${arg(cmd.args, 1)}")
            "declare" => attempt_move(model, "declare ${arg(cmd.args, 0)}")
            "play" => attempt_move(model, "play ${arg(cmd.args, 0)}")
            "new" => handle_new(model, arg(cmd.args, 0), arg(cmd.args, 1))
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE skat" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)} type help" }
        }
    }
    # A refused input changes no state, steps included; only an accepted
    # command counts as a step.
    if Str.starts_with(next.last_msg, "ERROR") { next } else { { ..next, steps: next.steps + 1 } }
}

## After an accepted human move, let the CPU seats answer in solo play.
after_move : Model -> Model
after_move = |model| if Str.starts_with(model.last_msg, "ERROR") { model } else { cpu_advance(model) }

help_text : Str
help_text = "COMMANDS: solo [on|off] (you p1 vs cpu p2+p3) | as p1|p2|p3|spectator | bid <value> | hold | pass | pickup | discard <card> <card> | declare clubs|spades|hearts|diamonds|grand|null | play <card> | new <seed> [hands] (keeps length if omitted) | next (rematch after game over, keeps setup) | quit. Case does not matter, extra words are refused. Cards are rank then suit: JC, 10H or TH, 7D. The Buttons row lists commands accepted right now, verbatim"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if model.solo and who != "p1" and who != "spectator" {
        # Solo play never shows a CPU hand.
        fail(model, "solo_view_is_p1")
    } else if seat_index(who) < seats or who == "spectator" {
        cpu_advance({ ..model, viewer: who, last_msg: "VIEWER ${who}" })
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

## Toggle solo play. Turning it on seats the human at `p1` and lets the
## CPU seats act at once if one is on turn.
handle_solo : Model, Str -> Model
handle_solo = |model, arg_text| {
    want = if arg_text == "" { !(model.solo) } else { arg_text == "on" }
    if arg_text != "" and arg_text != "on" and arg_text != "off" {
        fail(model, "invalid_solo")
    } else if want {
        on = { ..model, solo: Bool.True, viewer: "p1", last_msg: "SOLO on: you are p1, cpu plays p2 and p3" }
        moved = cpu_advance(on)
        if List.len(moved.moves) > List.len(model.moves) { { ..moved, last_msg: "SOLO on. ${moved.last_msg}" } } else { moved }
    } else {
        { ..model, solo: Bool.False, last_msg: "SOLO off: hotseat, as p1|p2|p3 to switch seats" }
    }
}

## After the match, start the next one at seed+1, keeping the mode.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "done" {
        fail(model, "match_not_over")
    } else {
        seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
        fresh = new_match(seed, model.hands_total, if model.solo { "p1" } else { model.viewer }, model.solo)
        moved = cpu_advance(fresh)
        { ..moved, last_msg: "NEXT match seed ${U64.to_str(seed)}. ${moved.last_msg}" }
    }
}

handle_new : Model, Str, Str -> Model
handle_new = |model, seed_text, hands_text| {
    seed = RocText.digits_u64_or(seed_text, 12, 0)
    # Omitting the length keeps the current match length, like `next`
    # keeps the whole setup; the seed wraps into range, never to 0.
    total = if hands_text == "" { model.hands_total } else { RocText.digits_u64_or(hands_text, 12, 0) }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if total < 1 or total > max_hands {
        { ..model, last_msg: "ERROR: invalid_hands" }
    } else {
        fresh = new_match(canon_seed(seed), total, if model.solo { "p1" } else { model.viewer }, model.solo)
        moved = cpu_advance(fresh)
        { ..moved, last_msg: "NEW match ${moved.last_msg}" }
    }
}

acting_seat : Model -> U64
acting_seat = |model| seat_index(model.viewer)

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## A move in canonical form: `bid 018` records as `bid 18`, `play 10h`
## as `play TH`, `declare GRAND` as `declare grand`. Unparseable moves
## keep their words; they are refused and never recorded.
normalize_move : List(Str) -> Str
normalize_move = |words| {
    verb = arg(words, 0)
    if verb == "bid" {
        value = RocText.digits_u64_or(arg(words, 1), 12, 0)
        if value > 0 { "bid ${U64.to_str(value)}" } else { Str.join_with(words, " ") }
    } else if verb == "discard" {
        a = parse_card(arg(words, 1))
        b = parse_card(arg(words, 2))
        if a < 32 and b < 32 { "discard ${card_name(a)} ${card_name(b)}" } else { Str.join_with(words, " ") }
    } else if verb == "declare" {
        k = parse_contract(lower_text(arg(words, 1)))
        if k < none { "declare ${contract_name(k)}" } else { Str.join_with(words, " ") }
    } else if verb == "play" {
        c = parse_card(arg(words, 1))
        if c < 32 { "play ${card_name(c)}" } else { Str.join_with(words, " ") }
    } else {
        Str.join_with(words, " ")
    }
}

## A recorded move line (`p1 play 10h`) in canonical form, for comparing
## a restored move list with the moves replay actually recorded.
canonical_move : Str -> Str
canonical_move = |line| {
    words = List.keep_if(Str.split_on(lower_text(line), " "), |w| w != "")
    "${arg(words, 0)} ${normalize_move(List.drop_first(words, 1))}"
}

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
            "hold" => do_hold(model, seat)
            "pass" => do_pass(model, seat)
            "pickup" => do_pickup(model, seat)
            "discard" => do_discard(model, seat, arg(words, 1), arg(words, 2))
            "declare" => do_declare(model, seat, arg(words, 1))
            "play" => do_play(model, seat, arg(words, 1))
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, "${seat_name(seat)} ${normalize_move(words)}") }
        }
    }
}

# --- Auction -------------------------------------------------------------------

do_bid : Model, U64, Str -> Model
do_bid = |model, seat, text| {
    value = RocText.digits_u64_or(text, 12, 0)
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else if seat != model.asker {
        fail(model, "answer_hold_or_pass")
    } else if !(is_game_value(value)) {
        fail(model, "not_a_game_value")
    } else if value <= model.bid_value {
        fail(model, "bid_too_low")
    } else if model.stage == 3 {
        won = log({ ..model, bid_value: value }, "${seat_name(seat)} bids ${U64.to_str(value)}")
        soloist(won, seat, "BID ${seat_name(seat)} ${U64.to_str(value)}")
    } else {
        bid = log({ ..model, bid_value: value, turn: model.answerer }, "${seat_name(seat)} bids ${U64.to_str(value)}")
        { ..bid, last_msg: "BID ${seat_name(seat)} ${U64.to_str(value)} TURN ${seat_name(model.answerer)} hold or pass" }
    }
}

do_hold : Model, U64 -> Model
do_hold = |model, seat| {
    if model.phase != "bid" or seat != model.answerer or model.stage == 3 {
        fail(model, "nothing_to_hold")
    } else {
        held = log({ ..model, turn: model.asker }, "${seat_name(seat)} holds ${U64.to_str(model.bid_value)}")
        { ..held, last_msg: "HOLD ${seat_name(seat)} ${U64.to_str(model.bid_value)} TURN ${seat_name(model.asker)}" }
    }
}

## A pass leaves the auction. After the first pair, rearhand bids to the
## seat left; after that the seat left is the soloist, or with no bid at
## all may still open, or the hand is played as ramsch.
do_pass : Model, U64 -> Model
do_pass = |model, seat| {
    if model.phase != "bid" {
        fail(model, "not_bidding")
    } else {
        out = log(model, "${seat_name(seat)} passes")
        said = "PASS ${seat_name(seat)}"
        left = if seat == model.asker { model.answerer } else { model.asker }
        if model.stage == 1 {
            rear = dealer_of(model.hand_no)
            { ..out, stage: 2, asker: rear, answerer: left, turn: rear, last_msg: "${said} TURN ${seat_name(rear)} bid" }
        } else if model.stage == 2 and model.bid_value > 0 {
            soloist(out, left, said)
        } else if model.stage == 2 {
            { ..out, stage: 3, asker: left, answerer: none, turn: left, last_msg: "${said} TURN ${seat_name(left)} bid or pass" }
        } else {
            start_ramsch(out, said)
        }
    }
}

soloist : Model, U64, Str -> Model
soloist = |model, seat, said| {
    won = log({ ..model, declarer: seat, phase: "skat", turn: seat }, "${seat_name(seat)} plays for ${U64.to_str(model.bid_value)}")
    { ..won, last_msg: "${said} SOLOIST ${seat_name(seat)} ${U64.to_str(model.bid_value)} pickup or declare" }
}

start_ramsch : Model, Str -> Model
start_ramsch = |model, said| {
    lead = fore(model.hand_no)
    started = log({ ..model, contract: ramsch, phase: "play", turn: lead }, "all pass: ramsch")
    { ..started, last_msg: "${said} RAMSCH TURN ${seat_name(lead)} leads" }
}

# --- Skat and declaration ------------------------------------------------------

do_pickup : Model, U64 -> Model
do_pickup = |model, seat| {
    if model.phase != "skat" {
        fail(model, "not_now")
    } else {
        up = log({ ..model, hands: RocList.replace_at(model.hands, seat, sort_cards(List.concat(hand_of(model, seat), model.skat))), skat: [], phase: "discard" }, "${seat_name(seat)} picks up the skat")
        { ..up, last_msg: "PICKUP ${seat_name(seat)} discard two cards" }
    }
}

do_discard : Model, U64, Str, Str -> Model
do_discard = |model, seat, one, two| {
    a = parse_card(one)
    b = parse_card(two)
    hand = hand_of(model, seat)
    if model.phase != "discard" {
        fail(model, "not_now")
    } else if a >= 32 or b >= 32 or a == b {
        fail(model, "two_different_cards")
    } else if !(List.contains(hand, a)) or !(List.contains(hand, b)) {
        fail(model, "not_in_hand")
    } else {
        away = log({ ..model, hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |c| c != a and c != b)), skat: [a, b], phase: "declare" }, "${seat_name(seat)} lays two cards away")
        { ..away, last_msg: "DISCARD ${seat_name(seat)} declare a game" }
    }
}

do_declare : Model, U64, Str -> Model
do_declare = |model, seat, text| {
    k = parse_contract(text)
    hand_game = model.phase == "skat"
    null_value = if hand_game { 35 } else { 23 }
    if model.phase != "skat" and model.phase != "declare" {
        fail(model, "not_now")
    } else if k == none {
        fail(model, "unknown_game")
    } else if k == null_game and model.bid_value > null_value {
        fail(model, "null_worth_less_than_bid")
    } else {
        twelve = List.concat(hand_of(model, seat), model.skat)
        mats = if k == null_game { 0 } else { matadors_of(twelve, k) }
        lead = fore(model.hand_no)
        how = if hand_game { " hand" } else { "" }
        declared = log({ ..model, contract: k, hand_game: hand_game, matadors: mats, phase: "play", turn: lead }, "${seat_name(seat)} declares ${contract_name(k)}${how}")
        { ..declared, last_msg: "DECLARE ${seat_name(seat)} ${contract_name(k)}${how} TURN ${seat_name(lead)} leads" }
    }
}

# --- Tricks ----------------------------------------------------------------------

## The play that takes a trick: the strongest trump, or else the strongest
## card of what was led; of equals the first.
trick_winner : List(Play), U64 -> Play
trick_winner = |trick, k| {
    lead = List.first(trick) ?? { seat: 0, card: 0 }
    List.fold(trick, lead, |best, p| {
        if is_trump(p.card, k) and !(is_trump(best.card, k)) {
            p
        } else if follows(p.card, k) == follows(best.card, k) and strength(p.card, k) > strength(best.card, k) {
            p
        } else {
            best
        }
    })
}

legal_cards : Model, U64 -> List(U64)
legal_cards = |model, seat| {
    hand = hand_of(model, seat)
    match List.first(model.trick) {
        Err(_) => hand
        Ok(lead) => {
            follow = List.keep_if(hand, |c| follows(c, model.contract) == follows(lead.card, model.contract))
            if List.is_empty(follow) { hand } else { follow }
        }
    }
}

do_play : Model, U64, Str -> Model
do_play = |model, seat, text| {
    c = parse_card(text)
    hand = hand_of(model, seat)
    if model.phase != "play" {
        fail(model, "not_playing")
    } else if c >= 32 {
        fail(model, "unknown_card")
    } else if !(List.contains(hand, c)) {
        fail(model, "not_in_hand")
    } else if !(List.contains(legal_cards(model, seat), c)) {
        fail(model, "must_follow")
    } else {
        placed = { ..model, hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |x| x != c)), trick: List.append(model.trick, { seat: seat, card: c }), played: List.append(model.played, c) }
        said = "PLAY ${seat_name(seat)} ${card_name(c)}"
        if List.len(placed.trick) == seats {
            finish_trick(placed, said)
        } else {
            nxt = (seat + 1) % seats
            { ..placed, turn: nxt, last_msg: "${said} TURN ${seat_name(nxt)}" }
        }
    }
}

finish_trick : Model, Str -> Model
finish_trick = |model, said| {
    winner = trick_winner(model.trick, model.contract).seat
    last = List.all(model.hands, |h| List.is_empty(h))
    won_cards = List.map(model.trick, |p| p.card)
    extra = if last and model.contract == ramsch { model.skat } else { [] }
    number = List.fold(model.tricks_won, 0.U64, |a, b| a + b) + 1
    after = log(
        {
            ..model,
            trick: [],
            last_trick: model.trick,
            taken: RocList.replace_at(model.taken, winner, List.concat(List.concat(list_at(model.taken, winner), won_cards), extra)),
            tricks_won: RocList.replace_at(model.tricks_won, winner, at(model.tricks_won, winner) + 1),
            turn: winner,
        },
        "trick ${U64.to_str(number)} to ${seat_name(winner)}",
    )
    if last {
        end_hand(after)
    } else if model.contract == null_game and winner == model.declarer {
        end_hand(after)
    } else {
        { ..after, last_msg: "${said} TRICK ${U64.to_str(number)} ${seat_name(winner)} TURN ${seat_name(winner)} leads" }
    }
}

# --- Scoring -------------------------------------------------------------------

i_at : List(I64), U64 -> I64
i_at = |list, idx| List.get(list, idx) ?? 0

## The soloist's result: whether the game was won, its value and the score.
reckon : Model -> { won : Bool, value : U64, delta : I64 }
reckon = |model| {
    d = model.declarer
    if model.contract == null_game {
        value = if model.hand_game { 35 } else { 23 }
        won = at(model.tricks_won, d) == 0
        delta = if won { value.to_i64_wrap() } else { 0 - (2.U64 * value).to_i64_wrap() }
        { won: won, value: value, delta: delta }
    } else {
        base = base_value(model.contract)
        pts = points_of(list_at(model.taken, d)) + points_of(model.skat)
        tricks = at(model.tricks_won, d)
        schneider = pts >= 90 or pts <= 30
        schwarz = tricks == 0 or tricks == 10
        hand_bonus = if model.hand_game { 1 } else { 0 }
        schneider_bonus = if schneider { 1 } else { 0 }
        schwarz_bonus = if schwarz { 1 } else { 0 }
        bonus = hand_bonus + schneider_bonus + schwarz_bonus
        value = base * (model.matadors + 1 + bonus)
        if value < model.bid_value {
            lost = ((model.bid_value + base - 1) / base) * base
            { won: Bool.False, value: lost, delta: 0 - (2 * lost).to_i64_wrap() }
        } else if pts >= 61 {
            { won: Bool.True, value: value, delta: value.to_i64_wrap() }
        } else {
            { won: Bool.False, value: value, delta: 0 - (2 * value).to_i64_wrap() }
        }
    }
}

## Score the hand, then deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    outcome = if model.contract == ramsch { ramsch_outcome(model) } else { soloist_outcome(model) }
    scored = log({ ..model, scores: outcome.scores }, "hand ${U64.to_str(model.hand_no)}: ${outcome.line}; ${scores_text(outcome.scores)}")
    if model.hand_no >= model.hands_total {
        best = List.fold(outcome.scores, i_at(outcome.scores, 0), |a, b| if b > a { b } else { a })
        top = List.keep_if(RocList.indices(seats), |s| i_at(outcome.scores, s) == best)
        winner = if List.len(top) == 1 { List.first(top) ?? none } else { none }
        result = if winner < none { "${seat_name(winner)} wins" } else { "tie" }
        done = log({ ..scored, phase: "done", winner: winner }, "game over: ${result}")
        { ..done, last_msg: "GAME ${result} ${scores_text(outcome.scores)} ${grade_line(done)} type next for a rematch" }
    } else {
        dealt = deal(scored)
        { ..dealt, last_msg: "HAND ${U64.to_str(model.hand_no)} ${outcome.line} ${scores_text(outcome.scores)} ${dealt.last_msg}" }
    }
}

## Ramsch: the seats with the most card points lose them.
ramsch_outcome : Model -> { scores : List(I64), line : Str }
ramsch_outcome = |model| {
    pts = List.map(RocList.indices(seats), |s| points_of(list_at(model.taken, s)))
    most = List.fold(pts, 0.U64, |a, b| if b > a { b } else { a })
    losers = List.keep_if(RocList.indices(seats), |s| at(pts, s) == most)
    names = Str.join_with(List.map(losers, seat_name), " ")
    scores = List.map_with_index(model.scores, |sc, i| if List.contains(losers, i) { sc - most.to_i64_wrap() } else { sc })
    { scores: scores, line: "ramsch: ${names} lose ${U64.to_str(most)}" }
}

soloist_outcome : Model -> { scores : List(I64), line : Str }
soloist_outcome = |model| {
    r = reckon(model)
    word = if r.won { "won" } else { "lost" }
    scores = RocList.replace_at(model.scores, model.declarer, i_at(model.scores, model.declarer) + r.delta)
    signed = if r.delta >= 0 { "+${I64.to_str(r.delta)}" } else { I64.to_str(r.delta) }
    { scores: scores, line: "${seat_name(model.declarer)} ${word} ${contract_name(model.contract)} worth ${U64.to_str(r.value)} (${signed})" }
}

scores_text : List(I64) -> Str
scores_text = |scores| Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${I64.to_str(i_at(scores, s))}"), " ")

# --- CPU seats (solo play) -----------------------------------------------------
#
# A CPU seat decides only from its own hand and public state: the auction
# (stage, asker, answerer, bid), the declared game, the trick and last
# trick, tricks taken and scores. It never reads another seat's hand, and
# reads the skat only as soloist (its own discards, in the declare phase).
# Its moves go through `act`, so they are journaled and replayed exactly.

## Let CPU seats (`p2`, `p3`) act until the human (`p1`) is on turn or the
## match ends. Bounded, though a few moves is the most that can queue up.
cpu_advance : Model -> Model
cpu_advance = |model| cpu_advance_n(model, 200)

cpu_advance_n : Model, U64 -> Model
cpu_advance_n = |model, left| {
    if !(model.solo) or model.phase == "done" or model.turn == 0 or model.turn >= seats or left == 0 {
        model
    } else {
        moved = act(model, model.turn, cpu_move(model, model.turn))
        if Str.starts_with(moved.last_msg, "ERROR") { moved } else { cpu_advance_n(moved, left - 1) }
    }
}

## How good `hand` looks for contract `k`: trumps, jacks, matadors, side
## aces and voids for suit and grand; low cards and few dangers for null.
cpu_eval : List(U64), U64 -> I64
cpu_eval = |hand, k| {
    if k == null_game {
        low = List.len(List.keep_if(hand, |c| rank(c) <= 2)).to_i64_wrap()
        dangers = List.len(List.keep_if(hand, |c| rank(c) >= 4 and rank(c) <= 6)).to_i64_wrap()
        low * 4 - dangers * 3 + (if points_of(hand) <= 15 { 6 } else { 0 })
    } else {
        trumps = List.len(List.keep_if(hand, |c| is_trump(c, k))).to_i64_wrap()
        jacks = List.len(List.keep_if(hand, is_jack)).to_i64_wrap()
        # Matadors against raise the value, not the chance of winning.
        mats = if List.contains(hand, card(3, 7)) { matadors_of(hand, k).to_i64_wrap() } else { 0 }
        side_aces = List.len(List.keep_if(hand, |c| rank(c) == 6 and !(is_trump(c, k)))).to_i64_wrap()
        voids = List.len(List.keep_if(RocList.indices(4), |st| st != k and List.all(hand, |c| is_jack(c) or suit(c) != st))).to_i64_wrap()
        short = if k == grand and jacks < 2 { (2 - jacks) * 6 } else if k < 4 and trumps < 4 { (4 - trumps) * 6 } else { 0 }
        trumps * 3 + jacks * 4 + mats * 2 + side_aces * 3 + voids * 2 + (points_of(hand) / 12).to_i64_wrap() - short
    }
}

## The best contract for `hand` at this bid; null only when it covers.
cpu_best_contract : List(U64), U64 -> U64
cpu_best_contract = |hand, bid_value|
    List.fold(RocList.indices(6), 0.U64, |best, k|
        if (k == null_game and bid_value > 23) or cpu_eval(hand, k) <= cpu_eval(hand, best) { best } else { k })

## The most this hand should bid: strength mapped to a game value, with a
## null-shaped hand always worth opening at 23.
cpu_bid_limit : List(U64) -> U64
cpu_bid_limit = |hand| {
    best = List.fold(RocList.indices(5), 0.I64, |top, k| if cpu_eval(hand, k) > top { cpu_eval(hand, k) } else { top })
    limit = if best >= 38 { 48 } else if best >= 34 { 36 } else if best >= 30 { 27 } else if best >= 26 { 23 } else if best >= 23 { 20 } else if best >= 20 { 18 } else { 0 }
    if cpu_eval(hand, null_game) >= 22 and limit < 23 { 23 } else { limit }
}

## The bid limit in this match situation: as the match runs out the CPU
## bids more desperately, most of all when trailing on the final hand,
## so late hands escalate instead of repeating the opening auction.
cpu_bid_limit_in : Model, U64, List(U64) -> U64
cpu_bid_limit_in = |model, seat, hand| {
    base = cpu_bid_limit(hand)
    best = List.fold(model.scores, i_at(model.scores, 0), |a, b| if b > a { b } else { a })
    bonus = if base == 0 {
        0
    } else if model.hand_no >= model.hands_total and i_at(model.scores, seat) < best {
        12
    } else if model.hand_no + 1 >= model.hands_total {
        6
    } else {
        0
    }
    if base + bonus > 59 { 59 } else { base + bonus }
}

## One CPU move, written the way `act` takes it.
cpu_move : Model, U64 -> Str
cpu_move = |model, seat| {
    hand = hand_of(model, seat)
    if model.phase == "bid" and seat == model.asker {
        value = next_value(model.bid_value)
        if value > 0 and value <= cpu_bid_limit_in(model, seat, hand) { "bid ${U64.to_str(value)}" } else { "pass" }
    } else if model.phase == "bid" {
        if model.bid_value <= cpu_bid_limit_in(model, seat, hand) { "hold" } else { "pass" }
    } else if model.phase == "skat" {
        # A very strong null or grand hand is declared as a hand game
        # instead of picking up; anything else takes the skat. (Three
        # top jacks with three ace-ten suits evaluates to 42 for grand,
        # though 45 for a suit game, where it has more trumps.)
        if cpu_eval(hand, null_game) >= 26 and model.bid_value <= 35 {
            "declare null"
        } else if cpu_eval(hand, grand) >= 42 and model.bid_value <= 48 {
            "declare grand"
        } else {
            "pickup"
        }
    } else if model.phase == "discard" {
        pair = cpu_discards(model, seat)
        "discard ${card_name(pair.one)} ${card_name(pair.two)}"
    } else if model.phase == "declare" {
        # Hand plus its own discards is the twelve it evaluated at discard
        # time, so the declared game is the one it discarded for.
        "declare ${contract_name(cpu_best_contract(List.concat(hand, model.skat), model.bid_value))}"
    } else {
        "play ${card_name(cpu_card(model, seat))}"
    }
}

## The two cards to lay away for the planned contract: low non-trump
## points, making a void where it can; high cards for null.
cpu_discards : Model, U64 -> { one : U64, two : U64 }
cpu_discards = |model, seat| {
    hand = hand_of(model, seat)
    k = cpu_best_contract(hand, model.bid_value)
    score = |c| {
        if k == null_game {
            strength(c, k).to_i64_wrap() * 10 + card_points(c).to_i64_wrap()
        } else {
            suit_len = List.len(List.keep_if(hand, |x| suit(x) == suit(c) and !(is_jack(x))))
            void_bonus = if !(is_trump(c, k)) and suit_len <= 2 { 15 } else { 0 }
            trump_penalty = if is_trump(c, k) { 0 - 60 } else { 0 }
            void_bonus + trump_penalty - card_points(c).to_i64_wrap() * 3 - rank(c).to_i64_wrap() * 2
        }
    }
    first = List.fold(hand, List.first(hand) ?? 0, |best, c| if score(c) > score(best) { c } else { best })
    rest = List.keep_if(hand, |c| c != first)
    second = List.fold(rest, List.first(rest) ?? first, |best, c| if score(c) > score(best) { c } else { best })
    { one: first, two: second }
}

## The other defender, or `none` for the soloist and in ramsch.
partner_of : Model, U64 -> U64
partner_of = |model, seat| if model.declarer < seats and seat != model.declarer { 3 - seat - model.declarer } else { none }

## Pick a legal card: win cheaply when the trick is worth it, smear
## points on a partner's trick, otherwise shed low; dump points in
## ramsch; duck under the soloist in null.
cpu_card : Model, U64 -> U64
cpu_card = |model, seat| {
    legal = legal_cards(model, seat)
    List.fold(legal, List.first(legal) ?? 0, |best, c| if cpu_card_score(model, seat, c) > cpu_card_score(model, seat, best) { c } else { best })
}

cpu_card_score : Model, U64, U64 -> I64
cpu_card_score = |model, seat, c| {
    k = model.contract
    trick = model.trick
    pts = card_points(c).to_i64_wrap()
    str = strength(c, k).to_i64_wrap()
    capped = if str > 20 { 20 } else { str }
    if k == null_game {
        winner = if List.is_empty(trick) { none } else { trick_winner(trick, k).seat }
        if seat == model.declarer {
            0 - str * 10 - pts
        } else if winner == model.declarer {
            0 - str * 10
        } else if List.any(trick, |p| p.seat == model.declarer) {
            0 - str
        } else {
            str * 10 + pts
        }
    } else if List.is_empty(trick) {
        if k == ramsch {
            0 - pts * 10 - capped - (if is_jack(c) { 50 } else { 0 })
        } else if seat == model.declarer {
            if is_jack(c) { str } else if rank(c) == 6 and !(is_trump(c, k)) { 60 } else if is_trump(c, k) { 40 + pts } else { 0 - pts * 2 - rank(c).to_i64_wrap() }
        } else if rank(c) == 6 and !(is_trump(c, k)) {
            60
        } else if is_trump(c, k) {
            0 - 60 - capped
        } else if rank(c) <= 2 {
            15 - rank(c).to_i64_wrap()
        } else if rank(c) == 3 {
            5
        } else {
            0 - pts
        }
    } else {
        winner = trick_winner(trick, k).seat
        wins = trick_winner(List.append(trick, { seat: seat, card: c }), k).seat == seat
        trick_pts = points_of(List.map(trick, |p| p.card)).to_i64_wrap()
        cost = pts * 2 + str
        if winner == partner_of(model, seat) {
            if wins {
                0 - 1000 - cost
            } else {
                # Smear points, cautiously while the soloist can still trump in.
                soloist_to_play = model.declarer < seats and !(List.any(trick, |p| p.seat == model.declarer))
                partner_card = List.first(List.keep_if(trick, |p| p.seat == winner)) ?? { seat: winner, card: 0 }
                safe = !(soloist_to_play) or is_trump(partner_card.card, k) or rank(partner_card.card) == 6
                if safe { pts * 10 - capped } else { pts * 2 - capped }
            }
        } else if wins {
            if k == ramsch {
                0 - 100 - trick_pts * 5 - cost
            } else {
                value = trick_pts * 8 + (if List.len(trick) == 2 { 20 } else { 0 }) + (if winner == model.declarer { 15 } else { 0 })
                value - cost * 3
            }
        } else if k == ramsch {
            pts * 10 - capped
        } else {
            0 - pts * 10 - capped - (if is_trump(c, k) { 50 } else { 0 })
        }
    }
}

# --- Projection ----------------------------------------------------------------

plays_text : List(Play) -> Str
plays_text = |plays| if List.is_empty(plays) { "(none)" } else { Str.join_with(List.map(plays, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }

auction_text : Model -> Str
auction_text = |model| {
    if model.phase != "bid" {
        if model.declarer < none { "${seat_name(model.declarer)} plays for ${U64.to_str(model.bid_value)}" } else { "everyone passed" }
    } else if model.stage == 3 {
        "${seat_name(model.asker)} may open or pass"
    } else {
        "${seat_name(model.asker)} bids to ${seat_name(model.answerer)}, at ${U64.to_str(model.bid_value)}"
    }
}

## The declared game and the bid, both public. The matador count is
## deliberately absent: it is only settled at scoring, and showing it
## would leak the soloist's top trumps (and the skat) to the defenders.
game_text : Model -> Str
game_text = |model| {
    if model.contract == none {
        "not declared"
    } else if model.contract == ramsch {
        "ramsch"
    } else {
        how = if model.hand_game { " hand" } else { "" }
        "${contract_name(model.contract)}${how}, bid ${U64.to_str(model.bid_value)}"
    }
}

mode_word : Model -> Str
mode_word = |model| if model.solo { "solo" } else { "hotseat" }

mode_text : Model -> Str
mode_text = |model| if model.solo { "mode: solo, you are p1, cpu plays p2 and p3" } else { "mode: hotseat, type solo to play cpu p2 and p3" }

## What the soloist still needs, from public facts only: card points in
## tricks taken never include the skat, so nothing hidden leaks.
goal_text : Model -> Str
goal_text = |model| {
    d = model.declarer
    if model.phase == "done" {
        if model.winner < none { "${seat_name(model.winner)} wins the match" } else { "match tied" }
    } else if model.contract == ramsch {
        "ramsch, most card points loses the hand"
    } else if model.contract == null_game {
        "${seat_name(d)} must take no trick (taken ${U64.to_str(at(model.tricks_won, d))})"
    } else if model.contract < none {
        pts = points_of(list_at(model.taken, d))
        if pts >= 61 { "${seat_name(d)} has 61+ in tricks" } else { "${seat_name(d)} needs ${U64.to_str(61 - pts)} more (61)" }
    } else if d < seats {
        "${seat_name(d)} needs 61 (null: no trick)"
    } else {
        "soloist needs 61 (null: no trick)"
    }
}

leader_text : Model -> Str
leader_text = |model| {
    best = List.fold(model.scores, i_at(model.scores, 0), |a, b| if b > a { b } else { a })
    top = List.keep_if(RocList.indices(seats), |s| i_at(model.scores, s) == best)
    who = if List.len(top) == 1 { seat_name(List.first(top) ?? none) } else { "tied" }
    "leader: ${who} ${I64.to_str(best)} (hand ${U64.to_str(model.hand_no)}/${U64.to_str(model.hands_total)}) goal: ${goal_text(model)}"
}

## The arcade lines: what wins, what loses, and how the match grades.
## All from public facts (tricks taken, scores, the bid), never from a
## hidden hand or the skat.
goal_line : Model -> Str
goal_line = |model| {
    d = model.declarer
    if model.phase == "done" {
        if model.winner < none { "GOAL: match over, ${seat_name(model.winner)} wins; next for a rematch" } else { "GOAL: match over, tied; next for a rematch" }
    } else if model.contract == ramsch {
        "GOAL: ramsch, fewest card points; most points loses them"
    } else if model.contract == null_game {
        "GOAL: ${seat_name(d)} takes no trick to win null; one trick loses double"
    } else if model.contract < none {
        pts = points_of(list_at(model.taken, d))
        if pts >= 61 { "GOAL: ${seat_name(d)} already has 61+ in tricks alone" } else { "GOAL: ${seat_name(d)} needs ${U64.to_str(61 - pts)} more card points (61 wins)" }
    } else if d < seats {
        "GOAL: ${seat_name(d)} bid ${U64.to_str(model.bid_value)}; declare a game worth at least that"
    } else {
        "GOAL: win the auction, then 61+ card points (null: no trick)"
    }
}

danger_line : Model -> Str
danger_line = |model| {
    d = model.declarer
    base = if model.phase == "done" {
        "DANGER: none, final scores locked"
    } else if model.contract == ramsch {
        pts = List.map(RocList.indices(seats), |s| points_of(list_at(model.taken, s)))
        most = List.fold(pts, 0.U64, |a, b| if b > a { b } else { a })
        if most == 0 { "DANGER: most card points loses; the skat joins the last trick" } else { "DANGER: ${U64.to_str(most)} card points is the ramsch losing pile so far" }
    } else if model.contract == null_game {
        "DANGER: one trick for ${seat_name(d)} ends null at double loss"
    } else if model.contract < none {
        taken_pts = points_of(list_at(model.taken, d))
        def_pts = List.fold(RocList.indices(seats), 0.U64, |acc, s| if s == d { acc } else { acc + points_of(list_at(model.taken, s)) })
        if def_pts >= 60 {
            "DANGER: defenders already have ${U64.to_str(def_pts)}; ${seat_name(d)} cannot reach 61"
        } else if taken_pts >= 61 {
            "DANGER: defenders chase schneider, ${seat_name(d)} chases the bonus"
        } else {
            "DANGER: defenders have ${U64.to_str(def_pts)}; 60 beats the soloist"
        }
    } else if d < seats {
        limit = if model.phase == "skat" { 35 } else { 23 }
        if model.bid_value > limit { "DANGER: null is barred above ${U64.to_str(limit)}; overbid loses double" } else { "DANGER: a game worth less than the bid loses double at the bid" }
    } else if model.bid_value > 0 {
        "DANGER: bid ${U64.to_str(model.bid_value)}; a game worth less loses double at the bid"
    } else {
        "DANGER: overbidding loses double; everyone passing means ramsch"
    }
    if model.phase != "done" and model.hand_no >= model.hands_total and List.len(Str.to_utf8(base)) <= 66 {
        "${base} FINAL HAND"
    } else {
        base
    }
}

best_other : Model, U64 -> I64
best_other = |model, seat| List.fold(RocList.indices(seats), 0 - 1000000, |acc, s| if s != seat and i_at(model.scores, s) > acc { i_at(model.scores, s) } else { acc })

grade_letter : I64 -> Str
grade_letter = |margin| if margin >= 100 { "S" } else if margin >= 50 { "A" } else if margin >= 25 { "B" } else if margin >= 1 { "C" } else { "D" }

grade_line : Model -> Str
grade_line = |model| {
    if model.phase == "done" {
        if model.solo {
            margin = i_at(model.scores, 0) - best_other(model, 0)
            letter = if model.winner == 0 { grade_letter(margin) } else if margin == 0 { "B" } else if margin >= -25 { "C" } else { "D" }
            "GRADE: ${letter} - p1 margin ${I64.to_str(margin)}"
        } else if model.winner < none {
            margin = i_at(model.scores, model.winner) - best_other(model, model.winner)
            "GRADE: ${grade_letter(margin)} - ${seat_name(model.winner)} wins by ${I64.to_str(margin)}"
        } else {
            best = List.fold(model.scores, i_at(model.scores, 0), |a, b| if b > a { b } else { a })
            "GRADE: C - tied at ${I64.to_str(best)}"
        }
    } else {
        best = List.fold(model.scores, i_at(model.scores, 0), |a, b| if b > a { b } else { a })
        top = List.keep_if(RocList.indices(seats), |s| i_at(model.scores, s) == best)
        left = if model.hands_total > model.hand_no { model.hands_total - model.hand_no } else { 0 }
        if List.len(top) == 1 {
            leader = List.first(top) ?? 0
            margin = best - best_other(model, leader)
            "GRADE: live, ${seat_name(leader)} leads by ${I64.to_str(margin)}, ${U64.to_str(left)} hands after this"
        } else {
            "GRADE: live, tied at ${I64.to_str(best)}, ${U64.to_str(left)} hands after this"
        }
    }
}

## The commands this viewer may send right now, verbatim. Move buttons
## appear only on the viewer's own turn (so a spectator or a waiting
## seat is never shown another seat's cards); otherwise the row offers
## the seat switch that gets play moving. Every label is accepted by
## the parser in this state: bid values are legal game values above
## the current bid, declare buttons respect the null limit, play
## buttons are exactly the legal cards, discard buttons are neutral
## pairs from the viewer's own hand (no evaluation, no hint).
button_commands : Model, Str -> List(Str)
button_commands = |model, viewer| {
    idx = seat_index(viewer)
    solo_toggle = if model.solo { "solo off" } else { "solo on" }
    if model.phase == "done" {
        seed = if model.seed >= 1000000006 { 1 } else { model.seed + 1 }
        ["next", "new ${U64.to_str(seed)} ${U64.to_str(model.hands_total)}", solo_toggle, "help"]
    } else if idx >= seats {
        if model.solo { ["as p1", solo_toggle, "help"] } else { ["as ${seat_name(model.turn)}", solo_toggle, "help"] }
    } else if model.turn != idx {
        if model.solo { ["as p1", solo_toggle, "help"] } else { ["as ${seat_name(model.turn)}", solo_toggle, "help"] }
    } else if model.phase == "bid" and idx == model.asker {
        v1 = next_value(model.bid_value)
        v2 = if v1 == 0 { 0 } else { next_value(v1) }
        v3 = if v2 == 0 { 0 } else { next_value(v2) }
        bids = List.map(List.keep_if([v1, v2, v3], |v| v > 0), |v| "bid ${U64.to_str(v)}")
        List.concat(bids, ["pass", solo_toggle, "help"])
    } else if model.phase == "bid" {
        ["hold", "pass", solo_toggle, "help"]
    } else if model.phase == "skat" {
        List.concat(["pickup"], List.concat(declare_buttons(model.bid_value, Bool.True), [solo_toggle, "help"]))
    } else if model.phase == "discard" {
        List.concat(discard_buttons(hand_of(model, idx)), [solo_toggle, "help"])
    } else if model.phase == "declare" {
        List.concat(declare_buttons(model.bid_value, Bool.False), [solo_toggle, "help"])
    } else if model.phase == "play" {
        List.concat(List.map(legal_cards(model, idx), |c| "play ${card_name(c)}"), [solo_toggle, "help"])
    } else {
        ["help"]
    }
}

declare_buttons : U64, Bool -> List(Str)
declare_buttons = |bid_value, hand_game| {
    limit = if hand_game { 35 } else { 23 }
    List.map(List.keep_if([3, 2, 1, 0, grand, null_game], |k| k != null_game or bid_value <= limit), |k| "declare ${contract_name(k)}")
}

## Neutral discard pairs by hand position, spread across the hand so a
## buttons-only player can always lay two away; typing any other pair
## works too. No hand evaluation is involved.
discard_buttons : List(U64) -> List(Str)
discard_buttons = |hand| {
    pairs = [[0, 1], [2, 3], [4, 5], [6, 7], [8, 9], [10, 11], [0, 11], [1, 10]]
    List.map(List.keep_if(pairs, |pair| at(pair, 0) < List.len(hand) and at(pair, 1) < List.len(hand)), |pair| "discard ${card_name(at(hand, at(pair, 0)))} ${card_name(at(hand, at(pair, 1)))}")
}

## The `Buttons: [cmd] [cmd] ...` rows, wrapped so no line passes 78
## columns; every bracket label is one verbatim command.
button_lines : Model, Str -> List(Str)
button_lines = |model, viewer| {
    wrapped = List.fold(button_commands(model, viewer), { lines: [], cur: "" }, |acc, cmd| {
        token = "[${cmd}]"
        if acc.cur == "" {
            { lines: acc.lines, cur: "Buttons: ${token}" }
        } else if List.len(Str.to_utf8(acc.cur)) + 1 + List.len(Str.to_utf8(token)) <= 78 {
            { lines: acc.lines, cur: "${acc.cur} ${token}" }
        } else {
            { lines: List.append(acc.lines, acc.cur), cur: "Buttons: ${token}" }
        }
    })
    if wrapped.cur == "" { wrapped.lines } else { List.append(wrapped.lines, wrapped.cur) }
}

## The lines one viewer may see: only that seat's hand, and the skat only
## while its soloist holds it.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    taken = Str.join_with(List.map(RocList.indices(seats), |s| "${seat_name(s)}=${U64.to_str(at(model.tricks_won, s))}"), " ")
    public = [
        "scores: ${scores_text(model.scores)} (hand ${U64.to_str(model.hand_no)} of ${U64.to_str(model.hands_total)})",
        leader_text(model),
        goal_line(model),
        danger_line(model),
        grade_line(model),
        "dealer ${seat_name(dealer_of(model.hand_no))}, forehand ${seat_name(fore(model.hand_no))}",
        "auction: ${auction_text(model)}",
        "game: ${game_text(model)}",
        "trick: ${plays_text(model.trick)}",
        "last trick: ${plays_text(model.last_trick)}",
        "tricks taken: ${taken}",
        mode_text(model),
    ]
    buttons = button_lines(model, viewer)
    if idx >= seats {
        List.concat(public, buttons)
    } else {
        prompt = if model.phase == "done" {
            ["match over: next starts a new match, or new <seed>"]
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.phase == "bid" and idx == model.asker {
            if next_value(model.bid_value) == 0 { ["your turn: pass, no higher game value"] } else { ["your turn: bid ${U64.to_str(next_value(model.bid_value))} or more, or pass"] }
        } else if model.phase == "bid" {
            ["your turn: hold ${U64.to_str(model.bid_value)} or pass"]
        } else if model.phase == "skat" {
            ["your turn: pickup, or declare a hand game"]
        } else if model.phase == "discard" {
            ["your turn: discard <card> <card>"]
        } else if model.phase == "declare" {
            ["your turn: declare clubs, spades, hearts, diamonds, grand or null"]
        } else {
            ["your turn: play one of ${hand_text(legal_cards(model, idx))}"]
        }
        skat_line = if idx == model.declarer and model.phase == "declare" { ["your skat: ${hand_text(model.skat)}"] } else { [] }
        List.concat(List.concat(List.concat(List.concat(["your hand: ${hand_text(hand_of(model, idx))}"], skat_line), prompt), public), buttons)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase != "done" { "turn=${seat_name(model.turn)}" } else if model.winner < none { "winner=${seat_name(model.winner)}" } else { "winner=tie" }
    "SKAT viewer=${model.viewer} mode=${mode_word(model)} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} ${scores_text(model.scores)}"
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
        Ui.page("Skat", [
            Ui.heading(1, "Skat as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("skat", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    # The semantic actions are exactly the Buttons row commands, so a
    # button deck, text box or terminal sending the label verbatim
    # always sends a command the parser accepts in this state.
    Ui.render_json(Ui.doc("Skat", root, List.map_with_index(button_commands(model, model.viewer), |cmd, i| Ui.action("b${U64.to_str(i)}", cmd, cmd))))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: the auction, the game, the trick in play
## and the last one, counts, scores and the journal. No card still held and
## no skat card appears.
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
    { key: "app_id", value: RocJson.String("skat") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "solo", value: RocJson.String(mode_word(model)) },
    { key: "leader", value: RocJson.String(leader_text(model)) },
    { key: "hand", value: num(model.hand_no) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.hand_no))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "auction", value: RocJson.String(auction_text(model)) },
    { key: "game", value: RocJson.String(game_text(model)) },
    { key: "trick", value: RocJson.String(plays_text(model.trick)) },
    { key: "last_trick", value: RocJson.String(plays_text(model.last_trick)) },
    { key: "tricks_taken", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(at(model.tricks_won, s)))) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("skat") },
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

## A snapshot is the seed, the match length and the accepted moves; restore
## replays them, so every hand is always the one the seed dealt and no
## snapshot can move a card. A move list that does not replay is refused.
## CPU moves are in the move list, so replay runs with the CPU off and
## never double-plays them; `solo` is an optional field older snapshots
## lack, and they restore as hotseat. The trailing `check` field is an
## additive suffix: older snapshots without it restore exactly as
## before, newer ones refuse any tampering with seed, length, moves,
## viewer, mode, steps or last message. Either way, forged fields are
## bounded: steps, message length and control characters, move length,
## and the mode word are all validated before replay.
snapshot_check : U64, U64, List(Str), Str, Str, U64, Str -> U64
snapshot_check = |seed, total, moves, viewer, solo_word, steps, last_msg| {
    text = "${U64.to_str(seed)}|${U64.to_str(total)}|${Str.join_with(moves, ";")}|${viewer}|${solo_word}|${U64.to_str(steps)}|${last_msg}"
    List.fold(Str.to_utf8(text), 0.U64, |h, b| (h * 131 + b.to_u64() + 1) % 1000000007)
}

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
    { key: "v", value: RocJson.String("SKAT-1") },
    { key: "seed", value: num(model.seed) },
    { key: "hands", value: num(model.hands_total) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "solo", value: RocJson.String(mode_word(model)) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "check", value: num(snapshot_check(model.seed, model.hands_total, model.moves, model.viewer, mode_word(model), model.steps, model.last_msg) + 1) },
]), "{}")

replay : Model, Str -> Model
replay = |model, line| {
    if Str.starts_with(model.last_msg, "ERROR") {
        model
    } else {
        words = List.keep_if(Str.split_on(lower_text(line), " "), |w| w != "")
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
        if RocJson.get_string_or(obj, "v", "") != "SKAT-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            total = RocJson.get_u64_or(obj, "hands", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            solo_word = RocJson.get_string_or(obj, "solo", "hotseat")
            solo = solo_word == "solo"
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            last_msg = RocJson.get_string_or(obj, "last_msg", "")
            check = RocJson.get_u64_or(obj, "check", 0)
            # Forgery bounds, applied to legacy snapshots too; every
            # snapshot this app has ever written sits inside them.
            msg_ok = List.len(Str.to_utf8(last_msg)) <= 512 and List.all(Str.to_utf8(last_msg), |b| b >= 32 and b != 127)
            moves_ok = List.all(moves, |mv| List.len(Str.to_utf8(mv)) <= 40)
            check_ok = check == 0 or check == snapshot_check(seed, total, moves, viewer, solo_word, steps, last_msg) + 1
            if seed == 0 or seed >= 1000000007 or total < 1 or total > max_hands or List.len(moves) > max_moves or !(seat_index(viewer) < seats or viewer == "spectator") or !(solo_word == "solo" or solo_word == "hotseat") or steps > 100000 or !(msg_ok) or !(moves_ok) or !(check_ok) {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, total, "p1", Bool.False), replay)
                # Recorded moves are canonical now; a legacy list with
                # aliases (`play 10h`) replays to the same game and is
                # compared in canonical form, so it still restores.
                if Str.starts_with(played.last_msg, "ERROR") or played.moves != List.map(moves, canonical_move) {
                    init(0)
                } else {
                    # Solo snapshots always view as p1, never a CPU hand.
                    { ..played, solo: solo, viewer: if solo { "p1" } else { viewer }, steps: steps, last_msg: last_msg }
                }
            }
        }
}

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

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
    List.keep_if(List.map(parts, parse_card), |c| c < 32)
}

## A trick written as cards, led by `p1`.
tr : Str -> List(Play)
tr = |text| List.map_with_index(cards(text), |c, i| { seat: i, card: c })

## A hand in play at a chosen moment: hands, game, the trick so far.
playing : List(Str), U64, List(Play) -> Model
playing = |hand_texts, k, trick| {
    m = init(7)
    { ..m, phase: "play", hands: List.map(hand_texts, |h| sort_cards(cards(h))), contract: k, trick: trick, turn: List.len(trick) % seats, declarer: 0 }
}

## A finished hand for the soloist `p1`, to score.
finished : U64, U64, U64, Str, List(U64) -> Model
finished = |k, mats, bid, won_text, tricks| {
    m = init(7)
    { ..m, contract: k, declarer: 0, matadors: mats, bid_value: bid, hand_game: Bool.False, skat: [], taken: [cards(won_text), [], []], tricks_won: tricks }
}

jacks_in : List(U64) -> U64
jacks_in = |hand| List.len(List.keep_if(hand, is_jack))

## The suit with the most cards that are not jacks.
bot_suit : List(U64) -> U64
bot_suit = |hand| {
    count = |st| List.len(List.keep_if(hand, |c| suit(c) == st and !(is_jack(c))))
    List.fold(RocList.indices(4), 0.U64, |best, st| if count(st) > count(best) { st } else { best })
}

## One move by the seat on turn: bid up to 23 with two jacks, pick up, lay
## the first two cards away, declare grand with three jacks or else the
## longest suit, and play the first legal card.
bot_step : Model -> Model
bot_step = |m| {
    s = m.turn
    who = seat_name(s)
    hand = hand_of(m, s)
    strong = jacks_in(hand) >= 2
    if m.phase == "done" {
        m
    } else if m.phase == "bid" and s == m.asker {
        value = next_value(m.bid_value)
        if strong and value <= 23 { run(m, ["as ${who}", "bid ${U64.to_str(value)}"]) } else { run(m, ["as ${who}", "pass"]) }
    } else if m.phase == "bid" {
        if strong and m.bid_value <= 23 { run(m, ["as ${who}", "hold"]) } else { run(m, ["as ${who}", "pass"]) }
    } else if m.phase == "skat" {
        run(m, ["as ${who}", "pickup"])
    } else if m.phase == "discard" {
        one = card_name(List.get(hand, 0) ?? 0)
        two = card_name(List.get(hand, 1) ?? 0)
        run(m, ["as ${who}", "discard ${one} ${two}"])
    } else if m.phase == "declare" {
        game = if jacks_in(hand) >= 3 { "grand" } else { contract_name(bot_suit(hand)) }
        run(m, ["as ${who}", "declare ${game}"])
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
    List.keep_if(List.map(words, parse_card), |c| c < 32)
}

## Hidden cards: every card the records name has been played this hand.
hides_hands : Model -> Bool
hides_hands = |model| List.all(card_tokens(records(model)), |c| List.contains(model.played, c))

## Seat `p3` bids 18, `p2` holds, `p3` passes, `p1` passes: `p2` plays.
won_auction : Model
won_auction = run(init(42), ["as p3", "bid 18", "as p2", "hold", "as p3", "pass", "as p1", "pass"])

# Cards: names round-trip, the deck is worth 120.
expect List.all(RocList.indices(32), |c| parse_card(card_name(c)) == c) and parse_card("10h") == parse_card("TH") and parse_card("jc") == card(3, 7) and parse_card("1H") == 32
expect points_of(RocList.indices(32)) == 120 and card_points(parse_card("AS")) == 11 and card_points(parse_card("JD")) == 2 and card_points(parse_card("9C")) == 0
expect sort_cards(cards("JC 7D AH")) == cards("7D AH JC") and hand_text([]) == "(empty)"

# Game values and matadors.
expect next_value(0) == 18 and next_value(18) == 20 and next_value(20) == 22 and next_value(22) == 23 and next_value(23) == 24
expect !(is_game_value(19)) and !(is_game_value(17)) and is_game_value(35) and is_game_value(48)
expect matadors_of(cards("JC JS"), grand) == 2 and matadors_of(cards("AC"), grand) == 4 and matadors_of(cards("JS"), 3) == 1
expect matadors_of(cards("JC JS JH JD AC TC 7D"), 3) == 6 and base_value(3) == 12 and base_value(0) == 9 and base_value(grand) == 24
expect parse_contract("grand") == grand and parse_contract("null") == null_game and parse_contract("clubs") == 3 and parse_contract("ramsch") == none

# A deal: ten cards each and two in the skat, every card once, the same
# seed deals the same cards, and middlehand opens.
expect {
    m = init(42)
    every = List.fold(m.hands, m.skat, |acc, h| List.concat(acc, h))
    List.all(m.hands, |h| List.len(h) == 10) and List.len(m.skat) == 2 and sort_cards(every) == RocList.indices(32)
    and m.turn == 2 and m.asker == 2 and m.answerer == 1 and m.phase == "bid"
    and init(42).hands == m.hands and init(43).hands != m.hands
}

# The auction: game values only, rising; holding and passing; the last seat
# standing plays for the last value.
expect {
    m = init(42)
    first = run(m, ["as p3", "bid 18"])
    run(m, ["as p3", "bid 17"]).last_msg == "ERROR: not_a_game_value"
    and run(m, ["as p3", "bid 19"]).last_msg == "ERROR: not_a_game_value"
    and run(m, ["as p2", "bid 18"]).last_msg == "ERROR: not_your_turn"
    and first.turn == 1
    and run(first, ["as p2", "bid 20"]).last_msg == "ERROR: answer_hold_or_pass"
    and run(first, ["as p2", "hold", "as p3", "bid 18"]).last_msg == "ERROR: bid_too_low"
    and won_auction.phase == "skat" and won_auction.declarer == 1 and won_auction.bid_value == 18 and won_auction.turn == 1
}

# Rearhand bids to the seat left and can win the auction.
expect {
    m = run(init(42), ["as p3", "bid 18", "as p2", "pass", "as p1", "bid 20", "as p3", "hold", "as p1", "pass"])
    m.phase == "skat" and m.declarer == 2 and m.bid_value == 20 and m.turn == 2
}

# With no bid, forehand may still open; if it passes the hand is ramsch.
expect {
    m = init(42)
    late = run(m, ["as p3", "pass", "as p1", "pass"])
    opened = run(late, ["as p2", "bid 18"])
    rams = run(late, ["as p2", "pass"])
    late.stage == 3 and late.turn == 1
    and run(late, ["as p2", "hold"]).last_msg == "ERROR: nothing_to_hold"
    and opened.phase == "skat" and opened.declarer == 1 and opened.bid_value == 18
    and rams.contract == ramsch and rams.phase == "play" and rams.turn == 1
}

# The skat: a hand game keeps it; picking it up means laying two away.
expect {
    w = won_auction
    hand = run(w, ["as p2", "declare grand"])
    up = run(w, ["as p2", "pickup"])
    held = hand_of(up, 1)
    a = card_name(List.get(held, 0) ?? 0)
    b = card_name(List.get(held, 1) ?? 0)
    away = run(up, ["as p2", "discard ${a} ${b}"])
    hand.hand_game and hand.contract == grand and hand.phase == "play" and hand.turn == 1 and hand.skat == w.skat
    and up.phase == "discard" and List.len(held) == 12 and up.skat == []
    and run(up, ["as p2", "discard ${a} ${a}"]).last_msg == "ERROR: two_different_cards"
    and away.phase == "declare" and List.len(hand_of(away, 1)) == 10 and List.len(away.skat) == 2
    and run(away, ["as p2", "pickup"]).last_msg == "ERROR: not_now"
    and run(away, ["as p2", "declare x"]).last_msg == "ERROR: unknown_game"
    and run(away, ["as p2", "declare clubs"]).contract == 3
    and !(run(away, ["as p2", "declare clubs"]).hand_game)
    and run({ ..away, bid_value: 24 }, ["as p2", "declare null"]).last_msg == "ERROR: null_worth_less_than_bid"
    and run({ ..away, bid_value: 23 }, ["as p2", "declare null"]).contract == null_game
    and run({ ..w, bid_value: 35 }, ["as p2", "declare null"]).contract == null_game
}

# Following: jacks are trump in suit and grand games, null has no trump.
expect {
    jd = { seat: 0, card: parse_card("JD") }
    ac = { seat: 0, card: parse_card("AC") }
    legal_cards(playing(["", "AC 7H JS", ""], 3, [jd]), 1) == cards("JS AC")
    and legal_cards(playing(["", "AC 7H JS", ""], null_game, [jd]), 1) == cards("7H JS AC")
    and legal_cards(playing(["", "AC 7H JS 8D", ""], null_game, [jd]), 1) == cards("8D")
    and legal_cards(playing(["", "JC 7C 8H", ""], grand, [ac]), 1) == cards("7C")
    and run(playing(["", "JC 7C 8H", ""], grand, [ac]), ["as p2", "play JC"]).last_msg == "ERROR: must_follow"
    and run(playing(["", "JC 7C 8H", ""], grand, [ac]), ["as p2", "play 7C"]).turn == 2
}

# Tricks: the best trump, else the best card of the suit led.
expect trick_winner(tr("AH 7H JD"), 1).seat == 2 and trick_winner(tr("TS AS KC"), grand).seat == 1
expect trick_winner(tr("TD JD AH"), null_game).seat == 1 and trick_winner(tr("AC 7D JD"), ramsch).seat == 2
expect trick_winner(tr("7S 8S 9S"), 3).seat == 2 and trick_winner(tr("JC JS 7C"), 3).seat == 0

# Scoring: won, lost, overbid, schneider and null.
expect {
    won = reckon(finished(3, 1, 18, "AC TC AS TS AH TH", [5, 3, 2]))
    lost = reckon(finished(3, 1, 18, "AC TC AS TS AH KH QH", [5, 3, 2]))
    over = reckon(finished(3, 1, 30, "AC TC AS TS AH TH", [5, 3, 2]))
    big = reckon(finished(3, 1, 18, "AC TC KC QC JC AS TS KS QS JS AH TH KH QH JH", [8, 1, 1]))
    won.won and won.value == 24 and won.delta == 24
    and !(lost.won) and lost.value == 24 and lost.delta == -48
    and !(over.won) and over.value == 36 and over.delta == -72
    and big.won and big.value == 36
}

expect {
    plain = finished(null_game, 0, 18, "", [0, 5, 5])
    clean = reckon(plain)
    hand = reckon({ ..plain, hand_game: Bool.True })
    caught = reckon(finished(null_game, 0, 18, "7D 8D 9D", [1, 0, 0]))
    clean.won and clean.value == 23 and hand.value == 35 and !(caught.won) and caught.delta == -46
}

# Ramsch: the seat or seats with the most card points lose them.
expect {
    base = init(7)
    m = { ..base, contract: ramsch, taken: [cards("AC TC"), cards("AS"), cards("KH")] }
    tie = { ..m, taken: [cards("AC"), cards("AS"), []] }
    ramsch_outcome(m).scores == [-21, 0, 0] and ramsch_outcome(tie).scores == [-11, -11, 0]
}

# Bots play a whole short match to the end.
expect {
    done = bot_steps(run(init(5), ["new 42 3"]), 400)
    done.phase == "done" and done.hand_no == 3 and List.len(done.moves) > 90
    and run(done, ["as p1", "pass"]).last_msg == "ERROR: game_over"
}

expect {
    done = bot_steps(run(init(5), ["new 77 2"]), 300)
    done.phase == "done" and done.hand_no == 2 and outcome_text(done) != "in_progress"
}

# Views: a seat sees its own hand, the soloist alone sees the skat it laid
# away, and records never name a card still held.
expect {
    m = init(42)
    w = run(won_auction, ["as p2", "pickup"])
    held = hand_of(w, 1)
    away = run(w, ["as p2", "discard ${card_name(List.get(held, 0) ?? 0)} ${card_name(List.get(held, 1) ?? 0)}"])
    (List.first(projection(m, "p2")) ?? "") == "your hand: ${hand_text(hand_of(m, 1))}"
    and !(List.any(projection(m, "spectator"), |l| Str.starts_with(l, "your hand")))
    and List.any(projection(away, "p2"), |l| l == "your skat: ${hand_text(away.skat)}")
    and !(List.any(projection(away, "p1"), |l| Str.starts_with(l, "your skat")))
}

expect {
    walk = List.fold(RocList.indices(120), { m: run(init(5), ["new 42 2"]), ok: Bool.True }, |acc, _| {
        next = bot_step(acc.m)
        { m: next, ok: acc.ok and hides_hands(next) }
    })
    walk.ok
}

# Snapshot and restore replay the moves; a move list that does not replay
# is refused.
expect {
    m = bot_steps(run(init(5), ["new 9 2"]), 40)
    r = restore(snapshot(m))
    r.hands == m.hands and r.moves == m.moves and r.scores == m.scores and r.phase == m.phase and r.turn == m.turn and r.skat == m.skat
}

## Steps the bots `count` times and checks that a restore at every step
## matches the game it came from.
replays_each_step : Model, U64 -> Bool
replays_each_step = |model, count|
    if count == 0 {
        Bool.True
    } else {
        next = bot_step(model)
        back = restore(snapshot(next))
        (back.hands == next.hands and back.moves == next.moves and back.phase == next.phase and back.turn == next.turn and back.trick == next.trick) and replays_each_step(next, count - 1)
    }

expect {
    opening = run(init(5), ["new 11 1"])
    walked = bot_steps(opening, 60)
    whole = bot_steps(walked, 200)
    resumed = bot_steps(restore(snapshot(walked)), 200)
    replays_each_step(opening, 60) and whole.phase == "done" and resumed.scores == whole.scores and resumed.winner == whole.winner
}

expect restore("not json").seed == 1 and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[\"p1 play JC\"],\"viewer\":\"p1\",\"steps\":1,\"last_msg\":\"\"}").seed == 1

# Commands.
expect {
    m = init(42)
    run(m, ["as p9"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["as spectator", "pass"]).last_msg == "ERROR: spectators_cannot_play"
    and Str.starts_with(run(m, ["frob"]).last_msg, "ERROR: unknown_command")
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["new 5 0"]).last_msg == "ERROR: invalid_hands"
    and run(m, ["new 5 2"]).hands_total == 2
    and run(m, ["quit"]).last_msg == "BYE skat"
    and Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS")
    and run(m, ["help"]).steps == m.steps + 1
}

# Solo play: default hotseat; `solo` seats the human at p1 and the CPU
# seats act at once, leaving the human on turn.
expect {
    m = run(init(42), ["solo"])
    !(init(42).solo)
    and m.solo and m.viewer == "p1" and m.turn == 0 and List.len(m.moves) >= 1
    and run(m, ["solo off"]).solo == Bool.False
    and run(m, ["cpu on"]).solo
    and run(m, ["solo maybe"]).last_msg == "ERROR: invalid_solo"
    and run(m, ["next"]).last_msg == "ERROR: match_not_over"
}

## One scripted human move in solo play, using the same hand evaluation
## the CPU uses; the CPU seats answer inside `update`.
human_step : Model -> Model
human_step = |m| if m.phase == "done" or m.turn != 0 { m } else { run(m, [cpu_move(m, 0)]) }

human_steps : Model, U64 -> Model
human_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| human_step(m))

# A whole solo match completes, then `next` starts seed+1 keeping solo.
expect {
    done = human_steps(run(init(5), ["new 42 1", "solo"]), 100)
    nxt = run(done, ["next"])
    done.phase == "done" and done.hand_no == 1 and outcome_text(done) != "in_progress"
    and nxt.seed == 43 and nxt.solo and nxt.phase != "done" and nxt.turn == 0
    and nxt.scores == [0, 0, 0] and Str.starts_with(nxt.last_msg, "NEXT match seed 43")
}

# A longer solo match also completes with the human always left on turn.
expect {
    done = human_steps(run(init(5), ["new 77 3", "solo"]), 300)
    done.phase == "done" and done.hand_no == 3
}

# Snapshot roundtrip in solo: CPU moves replay from the journal with the
# CPU off, so nothing double-plays and both copies finish alike.
expect {
    m = human_steps(run(init(5), ["new 9 2", "solo"]), 8)
    r = restore(snapshot(m))
    r.solo and r.viewer == "p1" and r.hands == m.hands and r.moves == m.moves
    and r.scores == m.scores and r.phase == m.phase and r.turn == m.turn and r.skat == m.skat
    and human_steps(r, 200).scores == human_steps(m, 200).scores
    and human_steps(r, 200).moves == human_steps(m, 200).moves
}

# An old snapshot without the solo field restores as hotseat.
expect !(restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p2\",\"steps\":0,\"last_msg\":\"\"}").solo)

# Hidden information in solo: p1's view names no CPU card still held, the
# records hide hands, and viewing as a CPU seat is refused.
expect {
    m = human_steps(run(init(5), ["new 42 2", "solo"]), 6)
    tokens = card_tokens(Str.join_with(projection(m, "p1"), " "))
    visible = |c| List.contains(hand_of(m, 0), c) or List.contains(m.played, c) or (m.declarer == 0 and List.contains(m.skat, c))
    List.all(tokens, visible)
    and hides_hands(m)
    and run(m, ["as p2"]).last_msg == "ERROR: solo_view_is_p1"
    and run(m, ["as p2"]).viewer == "p1"
}

# CPU judgement: strong hands bid, trump-short ace hands pass, it follows
# suit cheaply and smears points on its partner's trick.
expect {
    strong = cards("JC JS JH AC TC AS TS AH TH KD")
    weak = cards("AD TD AH TH AS TS AC 7C 8D 9S")
    duck = { ..playing(["", "7H KH 8D", ""], 1, [{ seat: 0, card: parse_card("AH") }]), declarer: 0 }
    smear = { ..playing(["", "", "TH 8H 9D"], 3, [{ seat: 0, card: parse_card("7H") }, { seat: 1, card: parse_card("AH") }]), declarer: 0 }
    cpu_bid_limit(strong) >= 36 and cpu_bid_limit(weak) == 0
    and cpu_move(duck, 1) == "play 7H"
    and cpu_move(smear, 2) == "play TH"
}

# The view advertises solo, the verbatim Buttons row, GOAL, DANGER and
# GRADE, and the leader/goal, within 78 columns.
expect {
    m = run(init(42), ["solo"])
    lines = projection(m, "p1")
    List.all(lines, |l| List.len(Str.to_utf8(l)) <= 78)
    and List.any(lines, |l| Str.starts_with(l, "Buttons: ["))
    and List.any(lines, |l| Str.starts_with(l, "GOAL:"))
    and List.any(lines, |l| Str.starts_with(l, "DANGER:"))
    and List.any(lines, |l| Str.starts_with(l, "GRADE:"))
    and List.any(lines, |l| Str.starts_with(l, "leader:"))
    and List.any(lines, |l| Str.starts_with(l, "mode: solo"))
    and List.any(projection(init(42), "p1"), |l| Str.starts_with(l, "mode: hotseat"))
}

## Every Buttons label, sent verbatim from this state, is accepted.
buttons_all_ok : Model -> Bool
buttons_all_ok = |model| List.all(button_commands(model, model.viewer), |cmd| !(Str.starts_with(run(model, [cmd]).last_msg, "ERROR")))

## A one-hand match on its last trick: `p1` the clubs soloist leads the
## jack of clubs, `p2` and `p3` follow with the 7 and 8.
final_hand : List(I64), Str -> Model
final_hand = |scores, taken_text| {
    base = playing(["JC", "7C", "8C"], 3, [])
    { ..base, skat: [], taken: [cards(taken_text), [], []], tricks_won: [4, 3, 2], bid_value: 18, matadors: 1, hand_no: 1, hands_total: 1, scores: scores, viewer: "p1", solo: Bool.False, declarer: 0 }
}

play_final : Model -> Model
play_final = |model| run(model, ["play JC", "as p2", "play 7C", "as p3", "play 8C"])

# Junk input is loud and changes nothing at all, steps included; in
# solo play a refused move does not even let the pending CPU seats act.
expect {
    m = init(42)
    junk = ["", "   ", "frob", "pass junk", "bid", "bid 18 extra", "bid 19", "play JC extra", "as p1 extra", "as p9", "solo on extra", "solo maybe", "new 5 2 extra", "new 0", "help junk", "next", "next junk", "discard JC", "declare", "hold", "pass", "quit junk"]
    pending = { ..init(42), solo: Bool.True, viewer: "p1" }
    refused = run(pending, ["bid 19"])
    List.all(junk, |cmd| {
        r = run(m, [cmd])
        Str.starts_with(r.last_msg, "ERROR") and r.moves == m.moves and r.hands == m.hands and r.skat == m.skat
        and r.scores == m.scores and r.phase == m.phase and r.turn == m.turn and r.viewer == m.viewer
        and r.solo == m.solo and r.steps == m.steps
    })
    and Str.starts_with(refused.last_msg, "ERROR") and refused.moves == [] and refused.turn == 2 and refused.steps == pending.steps
}

# Case and aliases canonicalise; the seed wraps into range instead of
# aliasing to 0, and `new` without a length keeps the match length.
expect {
    auction = run(init(42), ["AS P3", "BID 018", "As P2", "HOLD"])
    declared = run(won_auction, ["as p2", "DECLARE Grand"])
    played = run(playing(["TH", "", ""], grand, []), ["PLAY 10h"])
    auction.moves == ["p3 bid 18", "p2 hold"] and auction.turn == 2
    and declared.contract == grand and (List.last(declared.moves) ?? "") == "p2 declare grand"
    and played.moves == ["p1 play TH"]
    and init(1000000007).seed == 1 and init(1000000008).seed == 2
    and run(init(42), ["new 1000000007 2"]).seed == 1
    and restore(snapshot(run(init(42), ["new 1000000007 2"]))).seed == 1
    and run(run(init(5), ["new 42 3"]), ["new 43"]).hands_total == 3
    and run(run(init(5), ["new 42 3"]), ["new 43"]).seed == 43
}

# Buttons are state-aware and viewer-aware: a waiting seat or spectator
# is offered the seat switch, never another seat's cards; the asker
# gets legal bid values, the answerer hold/pass, the soloist pickup
# and legal declarations (null barred above its value), discard pairs
# from its own hand, and exactly the legal plays.
expect {
    m = init(42)
    bid = run(m, ["as p3", "bid 18"])
    up = run(won_auction, ["as p2", "pickup"])
    held = hand_of(up, 1)
    away = run(up, ["as p2", "discard ${card_name(List.get(held, 0) ?? 0)} ${card_name(List.get(held, 1) ?? 0)}"])
    follow = { ..playing(["", "JC 7C 8H", ""], grand, [{ seat: 0, card: parse_card("AC") }]), viewer: "p2" }
    wide = playing(["7D 8D 9D QD KD TD AD 7H 8H 9H", "", ""], grand, [])
    button_commands(m, "spectator") == ["as p3", "solo on", "help"]
    and button_commands(m, "p1") == ["as p3", "solo on", "help"]
    and List.contains(button_commands(m, "p3"), "bid 18")
    and List.contains(button_commands(m, "p3"), "bid 22")
    and List.contains(button_commands(m, "p3"), "pass")
    and !(List.contains(button_commands(m, "p3"), "hold"))
    and List.all(button_commands(m, "p3"), |cmd| !(Str.starts_with(cmd, "play")) and !(Str.starts_with(cmd, "discard")))
    and button_commands(bid, "p2") == ["hold", "pass", "solo on", "help"]
    and button_commands(bid, "p3") == ["as p2", "solo on", "help"]
    and List.contains(button_commands(won_auction, "p2"), "pickup")
    and List.contains(button_commands(won_auction, "p2"), "declare null")
    and !(List.contains(button_commands({ ..won_auction, bid_value: 36 }, "p2"), "declare null"))
    and List.len(button_commands(up, "p2")) == 10
    and List.all(List.take_first(button_commands(up, "p2"), 8), |cmd| Str.starts_with(cmd, "discard "))
    and buttons_all_ok(up)
    and List.contains(button_commands(away, "p2"), "declare clubs")
    and !(List.contains(button_commands(away, "p2"), "pickup"))
    and List.contains(button_commands(follow, "p2"), "play 7C")
    and !(List.contains(button_commands(follow, "p2"), "play JC"))
    and !(List.contains(button_commands(follow, "p2"), "play 8H"))
    and List.all(projection(up, "p2"), |l| List.len(Str.to_utf8(l)) <= 78)
    and List.all(projection(wide, "p1"), |l| List.len(Str.to_utf8(l)) <= 78)
    and buttons_all_ok(m)
    and buttons_all_ok(bid)
}

# GOAL, DANGER and GRADE come from public facts; the declared game
# never shows the matador count that would leak the soloist's trumps.
expect {
    m = init(42)
    null_game_model = { ..m, contract: null_game, declarer: 0 }
    goal_line(m) == "GOAL: win the auction, then 61+ card points (null: no trick)"
    and danger_line(m) == "DANGER: overbidding loses double; everyone passing means ramsch"
    and grade_line(m) == "GRADE: live, tied at 0, 8 hands after this"
    and goal_line(null_game_model) == "GOAL: p1 takes no trick to win null; one trick loses double"
    and danger_line(null_game_model) == "DANGER: one trick for p1 ends null at double loss"
    and game_text({ ..won_auction, contract: 3, matadors: 4 }) == "clubs, bid 18"
    and List.len(Str.split_on(danger_line(final_hand([0, 0, 0], "AC TC AS TS AH TH")), "FINAL HAND")) == 2
}

# Snapshot forgery is bounded: legacy snapshots restore byte-identical
# in state (aliases canonicalised), while forged steps, a control
# character message, a bogus mode, an overlong move or a wrong check
# value are all refused. New snapshots carry the additive check field.
expect {
    legacy = restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p2\",\"steps\":5,\"last_msg\":\"HELLO\"}")
    alias = restore("{\"v\":\"SKAT-1\",\"seed\":42,\"hands\":9,\"moves\":[\"p3 bid 018\",\"p2 hold\"],\"viewer\":\"p3\",\"steps\":2,\"last_msg\":\"\"}")
    legacy.seed == 9 and legacy.steps == 5 and legacy.last_msg == "HELLO" and legacy.viewer == "p2" and !(legacy.solo)
    and alias.moves == ["p3 bid 18", "p2 hold"] and alias.turn == 2
    and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p1\",\"steps\":100001,\"last_msg\":\"\"}").seed == 1
    and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p1\",\"steps\":0,\"last_msg\":\"GAME p1 wins\\nFAKE\"}").seed == 1
    and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p1\",\"solo\":\"maybe\",\"steps\":0,\"last_msg\":\"\"}").seed == 1
    and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[\"p3 bid 18 paddingpaddingpaddingpaddingpadding\"],\"viewer\":\"p1\",\"steps\":0,\"last_msg\":\"\"}").seed == 1
    and restore("{\"v\":\"SKAT-1\",\"seed\":9,\"hands\":2,\"moves\":[],\"viewer\":\"p1\",\"solo\":\"hotseat\",\"steps\":0,\"last_msg\":\"\",\"check\":999999}").seed == 1
    and List.len(Str.split_on(snapshot(init(42)), "\"check\"")) == 2
}

# The CPU escalates late in the match and declares strong hand games
# instead of always picking up the skat.
expect {
    strong = cards("JC JS JH AC TC AS TS AH TH KD")
    weak = cards("AD TD AH TH AS TS AC 7C 8D 9S")
    late = { ..init(42), hand_no: 9, hands_total: 9, scores: [-50, 0, 0] }
    null_hand = { ..init(42), phase: "skat", turn: 0, declarer: 0, bid_value: 18, hands: [cards("7D 8D 9D 7H 8H 9H 7S 8S 9S 7C"), [], []] }
    grand_hand = { ..null_hand, bid_value: 24, hands: [strong, [], []] }
    cpu_bid_limit_in(late, 0, strong) > cpu_bid_limit(strong)
    and cpu_bid_limit_in(late, 0, weak) == 0
    and cpu_move(null_hand, 0) == "declare null"
    and cpu_move(grand_hand, 0) == "declare grand"
}

# A whole solo match played only with Buttons labels: every human
# command is taken from the row, every label in every visited state is
# accepted verbatim, and the match completes with a grade and a
# rematch button.
expect {
    start = run(init(5), ["new 42 1", "solo"])
    walk = List.fold(RocList.indices(200), { m: start, ok: Bool.True }, |acc, _| {
        if acc.m.phase == "done" {
            acc
        } else {
            buttons = button_commands(acc.m, acc.m.viewer)
            desired = if acc.m.turn == 0 { cpu_move(acc.m, 0) } else { "as p1" }
            choice = if List.contains(buttons, desired) { desired } else { List.first(buttons) ?? "help" }
            next = run(acc.m, [choice])
            { m: next, ok: acc.ok and List.contains(buttons, choice) and buttons_all_ok(acc.m) and !(Str.starts_with(next.last_msg, "ERROR")) }
        }
    })
    walk.ok and walk.m.phase == "done" and outcome_text(walk.m) != "in_progress"
    and Str.starts_with(grade_line(walk.m), "GRADE:")
    and List.contains(button_commands(walk.m, walk.m.viewer), "next")
    and buttons_all_ok(walk.m)
}

# Winning to completion with button labels: the soloist already has
# 63 in tricks, takes the last trick, wins the match, and `next`
# rematches at seed+1 keeping the one-hand setup and the viewer.
expect {
    w0 = final_hand([0, 0, 0], "AC TC AS TS AH TH")
    w1 = run(w0, ["play JC"])
    w2 = run(w1, ["as p2"])
    w3 = run(w2, ["play 7C"])
    w4 = run(w3, ["as p3"])
    w5 = run(w4, ["play 8C"])
    nxt = run(w5, ["next"])
    List.contains(button_commands(w0, "p1"), "play JC") and buttons_all_ok(w0)
    and List.contains(button_commands(w1, "p1"), "as p2")
    and !(List.contains(button_commands(w1, "p1"), "play 7C"))
    and List.contains(button_commands(w2, "p2"), "play 7C")
    and List.contains(button_commands(w3, "p2"), "as p3")
    and List.contains(button_commands(w4, "p3"), "play 8C")
    and w5.phase == "done" and w5.winner == 0 and w5.scores == [24, 0, 0]
    and grade_line(w5) == "GRADE: C - p1 wins by 24"
    and Str.starts_with(w5.last_msg, "GAME p1 wins")
    and List.contains(button_commands(w5, w5.viewer), "next")
    and List.contains(button_commands(w5, w5.viewer), "new 8 1")
    and buttons_all_ok(w5)
    and List.all(projection(w5, w5.viewer), |l| List.len(Str.to_utf8(l)) <= 78)
    and nxt.seed == 8 and nxt.hands_total == 1 and nxt.viewer == "p3" and nxt.phase == "bid" and nxt.scores == [0, 0, 0]
}

# Losing to completion with button labels: the soloist is schneidered
# on 9 points, loses double the raised value, and `p2` wins the match.
expect {
    l0 = final_hand([0, 10, 0], "KH QH")
    done = play_final(l0)
    List.contains(button_commands(l0, "p1"), "play JC") and buttons_all_ok(l0)
    and done.phase == "done" and done.winner == 1 and done.scores == [-72, 10, 0]
    and grade_line(done) == "GRADE: C - p2 wins by 10"
    and Str.starts_with(done.last_msg, "GAME p2 wins")
    and List.contains(button_commands(done, done.viewer), "next")
    and buttons_all_ok(done)
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
