import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import primitives.Cohort

## rummy-500: two-seat Rummy 500 to 500 with per-viewer hands, digging
## into the discard pile, melds, lay-offs onto any meld and hand scores
## that can go negative.
##
## Pure and deterministic: each round's deck is shuffled from the match
## seed and the round number, never from a clock, so the same commands give
## the same game on every platform.
##
## - Seats `p1` and `p2` each get thirteen cards. One card starts the
##   discard pile and the rest is the stock. The deal alternates, starting
##   with `p1`, and the non-dealer plays first.
## - A turn starts with a draw: the top of the stock, or any card of the
##   discard pile together with every card above it. A card dug out from
##   under others must be melded or laid off that same turn, and the pile
##   may only be dug into when that is possible. A top card taken alone
##   may not be discarded again in the same turn.
## - Then the seat may meld sets (three or four of a rank) and runs (three
##   or more in sequence in one suit, ace high after the king or low before
##   the two, never both), lay single cards off onto any meld on the table,
##   and must end by discarding, unless it has no cards left.
## - The round ends when a seat runs out of cards, or when the turn that
##   drew the last stock card ends. Each seat scores the cards it put on
##   the table and loses the cards still in its hand, so a round can score
##   below zero. Cards count face value, court cards 10 and aces 15, or 1
##   in a run below the two.
## - After a round, a seat at 500 or more with the higher score wins; a tie
##   plays another round.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; a spectator sees no hand. The discard pile and
##   the table are public. Records carry no hidden card.
## - `cpu` plays the whole turn of the seat on turn (for solo play, call it
##   on the other seat's turn), deciding from that seat's hand and public
##   facts only, and records the same canonical moves a human would, so
##   snapshots replay unchanged. `hint` suggests the next move, but only
##   to the seat on turn, so it can never leak that seat's hand. `next`
##   starts a rematch once the match is over.

Model : {
    seed : U64,
    round : U64,
    stock : List(U64),
    pile : List(U64),
    hands : List(List(U64)),
    melds : List(List(U64)),
    owner : List(U64),
    must : U64,
    took : U64,
    phase : Str,
    turn : U64,
    scores : List(I64),
    winner : U64,
    viewer : Str,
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
seat_names = ["p1", "p2"]

max_seats : U64
max_seats = 2

game_target : I64
game_target = 500

max_journal : U64
max_journal = 200

max_moves : U64
max_moves = 20000

none : U64
none = 52

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = { difficulty: "normal",
        seed: seed,
        round: 0,
        stock: [],
        pile: [],
        hands: [[], []],
        melds: [],
        owner: List.repeat(max_seats, 52),
        must: none,
        took: none,
        phase: "draw",
        turn: 0,
        scores: [0, 0],
        winner: max_seats,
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

# --- Card values ---------------------------------------------------------------

## Where a card sits in a run: with `low`, the ace comes before the two;
## otherwise it comes after the king.
order_of : U64, Bool -> U64
order_of = |card, low| if low { (rank(card) + 1) % 13 } else { rank(card) }

## The card of `st` at run position `order`.
card_at : U64, U64, Bool -> U64
card_at = |st, order, low| st * 13 + (if low { (order + 12) % 13 } else { order })

## Points for a card in hand: two to nine face value, ten and court cards
## 10, aces 15.
hand_value : U64 -> I64
hand_value = |card| {
    r = rank(card)
    if r == 12 { 15 } else if r >= 8 { 10 } else { (r + 2).to_i64_wrap() }
}

## Points for a card on the table: an ace below the two counts 1.
table_value : U64, List(U64) -> I64
table_value = |card, meld| if rank(card) == 12 and is_low_run(meld) { 1 } else { hand_value(card) }

# --- Melds ---------------------------------------------------------------------

same_rank : List(U64) -> Bool
same_rank = |cards| List.all(cards, |c| rank(c) == rank(List.first(cards) ?? 0))

same_suit : List(U64) -> Bool
same_suit = |cards| List.all(cards, |c| suit(c) == suit(List.first(cards) ?? 0))

## The cards fill one unbroken stretch of run positions.
consecutive : List(U64), Bool -> Bool
consecutive = |cards, low| {
    orders = List.map(cards, |c| order_of(c, low))
    lo = List.fold(orders, 13.U64, |m, o| if o < m { o } else { m })
    hi = List.fold(orders, 0.U64, |m, o| if o > m { o } else { m })
    if List.is_empty(cards) { Bool.False } else { hi + 1 == lo + List.len(cards) and distinct(orders) == List.len(cards) }
}

is_set : List(U64) -> Bool
is_set = |cards| List.len(cards) >= 3 and List.len(cards) <= 4 and same_rank(cards) and distinct(cards) == List.len(cards)

is_run : List(U64) -> Bool
is_run = |cards| List.len(cards) >= 3 and same_suit(cards) and (consecutive(cards, Bool.False) or consecutive(cards, Bool.True))

## A run that only holds together with the ace below the two.
is_low_run : List(U64) -> Bool
is_low_run = |cards| is_run(cards) and !(consecutive(cards, Bool.False))

valid_meld : List(U64) -> Bool
valid_meld = |cards| List.all(cards, |c| c < 52) and (is_set(cards) or is_run(cards))

## A meld in display order: a set by suit, a run from its lowest card.
arrange : List(U64) -> List(U64)
arrange = |cards| {
    if is_run(cards) {
        low = !(consecutive(cards, Bool.False))
        st = suit(List.first(cards) ?? 0)
        List.keep_if(List.map(RocList.indices(13), |o| card_at(st, o, low)), |c| List.contains(cards, c))
    } else {
        sort_cards(cards)
    }
}

## Whether `card` may join meld `idx` on the table.
extends : List(List(U64)), U64, U64 -> Bool
extends = |melds, idx, card| idx < List.len(melds) and valid_meld(List.append(list_at(melds, idx), card))

lay_target : List(List(U64)), U64 -> U64
lay_target = |melds, card| List.fold(RocList.indices(List.len(melds)), List.len(melds), |found, i| if found == List.len(melds) and extends(melds, i, card) { i } else { found })

## Three cards in a row of one suit around `card`, two of them from `pool`.
run_window_ok : U64, List(U64), Bool, U64 -> Bool
run_window_ok = |card, pool, low, start| {
    o = order_of(card, low)
    start + 2 <= 12 and List.all([start, start + 1, start + 2], |x| x == o or List.contains(pool, card_at(suit(card), x, low)))
}

can_run_in : U64, List(U64), Bool -> Bool
can_run_in = |card, pool, low| {
    o = order_of(card, low)
    List.any(List.keep_if([0, 1, 2], |d| d <= o), |d| run_window_ok(card, pool, low, o - d))
}

## Whether `card` can go on the table at once: in a new meld with cards from
## `pool`, or laid off onto a meld already there.
meldable : U64, List(U64), List(List(U64)) -> Bool
meldable = |card, pool, melds| {
    others = List.keep_if(pool, |c| c != card)
    pair = List.len(List.keep_if(others, |c| rank(c) == rank(card))) >= 2
    pair or can_run_in(card, others, Bool.False) or can_run_in(card, others, Bool.True) or lay_target(melds, card) < List.len(melds)
}

# --- Dealing -----------------------------------------------------------------

## The 52 cards in the seeded order for one round.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, round| Cards.draw_shuffle(Rng.step(seed * 2654435761 + round * 40503 + 501)).deck

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

## `p1` deals the first round, then the deal alternates.
dealer_of : U64 -> U64
dealer_of = |round| (round + 1) % 2

## The non-dealer, who plays first.
leader_of : U64 -> U64
leader_of = |round| round % 2

## Deal the next round: thirteen cards each, alternately, starting with the
## non-dealer, then one card face up to start the discard pile.
deal : Model -> Model
deal = |model| {
    round = model.round + 1
    deck = shuffled(model.seed, round)
    lead = leader_of(round)
    hands = List.map(RocList.indices(2), |s| sort_cards(List.map(List.keep_if(RocList.indices(26), |k| (lead + k) % 2 == s), |k| List.get(deck, k) ?? 0)))
    base = {
        ..model,
        round: round,
        stock: List.drop_first(deck, 27),
        pile: [List.get(deck, 26) ?? 0],
        hands: hands,
        melds: [],
        owner: List.repeat(max_seats, 52),
        must: none,
        took: none,
        phase: "draw",
        turn: lead,
    }
    logged = log(base, "round ${U64.to_str(round)} dealt by ${seat_name(dealer_of(round))}, upcard ${card_name(List.get(deck, 26) ?? 0)}")
    { ..logged, last_msg: "DEAL round ${U64.to_str(round)} dealer ${seat_name(dealer_of(round))} TURN ${seat_name(lead)} draw" }
}

# --- Command dispatch --------------------------------------------------------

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
    cmd = Line.parse_line(raw)
    if cmd.command == "reset" {
        init(model.seed)
    } else {
        next = match cmd.command {
            "" => model
            "as" => handle_as(model, arg(cmd.args, 0))
            "draw" => act(model, acting_seat(model), "draw")
            "take" => act(model, acting_seat(model), "take ${arg(cmd.args, 0)}")
            "meld" => act(model, acting_seat(model), Str.join_with(List.prepend(cmd.args, "meld"), " "))
            "lay" => act(model, acting_seat(model), Str.join_with(List.prepend(cmd.args, "lay"), " "))
            "discard" => act(model, acting_seat(model), "discard ${arg(cmd.args, 0)}")
            "cpu" => handle_cpu(model)
            "hint" => handle_hint(model)
            "next" => handle_next(model)
            "rematch" => handle_next(model)
            "new" => handle_new(model, arg(cmd.args, 0))
            "help" => { ..model, last_msg: help_text }
            "usage" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE rummy-500" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
        if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
    }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|spectator | draw | take <card> | meld <card> <card> <card>... | lay <card> [meld number] | discard <card> | cpu | hint | next | new <seed> | reset | help | usage | quit. Cards are rank then suit: AC, 10D or TD, QS, 5H. cpu plays the whole turn of the seat on turn; hint advises that seat and is shown only to it; next rematches after the match ends"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < max_seats or who == "spectator" {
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

## Rematch after the match ends: the next seed in line, same viewer, so a
## solo player can keep going without picking a seed. Mid-match it refuses.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "done" {
        fail(model, "match_in_progress")
    } else {
        seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
        fresh = new_match(seed, model.viewer)
        { ..fresh, last_msg: "NEXT match ${fresh.last_msg}" }
    }
}

## A hint names cards from the hand of the seat on turn, so it is given
## only when the viewer is that seat; anyone else would learn hidden cards.
handle_hint : Model -> Model
handle_hint = |model| {
    if model.phase == "done" {
        fail(model, "game_over")
    } else if acting_seat(model) != model.turn {
        fail(model, "hint_only_for_seat_on_turn")
    } else {
        choice = cpu_action(model)
        if choice.move == "" {
            fail(model, "no_legal_move")
        } else {
            { ..model, last_msg: "HINT ${seat_name(model.turn)}: ${choice.move} - ${choice.why}" }
        }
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
    if seat >= max_seats {
        fail(model, "spectators_cannot_play")
    } else if model.phase == "done" {
        fail(model, "game_over")
    } else if model.turn != seat {
        fail(model, "not_your_turn")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match verb {
            "draw" => do_draw(model, seat)
            "take" => do_take(model, seat, arg(words, 1))
            "meld" => do_meld(model, seat, List.drop_first(words, 1))
            "lay" => do_lay(model, seat, arg(words, 1), arg(words, 2))
            "discard" => do_discard(model, seat, arg(words, 1))
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, "${seat_name(seat)} ${Str.join_with(words, " ")}") }
        }
    }
}

# --- Moves ---------------------------------------------------------------------

do_draw : Model, U64 -> Model
do_draw = |model, seat| {
    if model.phase != "draw" {
        fail(model, "already_drew")
    } else {
        card = List.first(model.stock) ?? none
        if card >= 52 {
            fail(model, "stock_empty")
        } else {
            next = {
                ..model,
                stock: List.drop_first(model.stock, 1),
                hands: RocList.replace_at(model.hands, seat, sort_cards(List.append(hand_of(model, seat), card))),
                phase: "play",
                must: none,
                took: none,
            }
            { ..log(next, "${seat_name(seat)} draws from the stock"), last_msg: "DREW from the stock TURN ${seat_name(seat)} play" }
        }
    }
}

do_take : Model, U64, Str -> Model
do_take = |model, seat, text| {
    card = parse_card(text)
    n = List.len(model.pile)
    idx = List.fold(RocList.indices(n), n, |found, i| if (List.get(model.pile, i) ?? none) == card { i } else { found })
    if model.phase != "draw" {
        fail(model, "already_drew")
    } else if card >= 52 {
        fail(model, "invalid_card")
    } else if idx >= n {
        fail(model, "not_in_pile")
    } else {
        taken = List.drop_first(model.pile, idx)
        hand = sort_cards(List.concat(hand_of(model, seat), taken))
        dug = idx + 1 < n
        if dug and !(meldable(card, hand, model.melds)) {
            fail(model, "cannot_meld_${card_name(card)}")
        } else {
            next = {
                ..model,
                pile: List.take_first(model.pile, idx),
                hands: RocList.replace_at(model.hands, seat, hand),
                phase: "play",
                must: if dug { card } else { none },
                took: if dug { none } else { card },
            }
            note = if dug { "${seat_name(seat)} digs ${deck_text(taken)} out of the pile and must meld ${card_name(card)}" } else { "${seat_name(seat)} takes ${card_name(card)} from the pile" }
            { ..log(next, note), last_msg: "TOOK ${deck_text(taken)}" }
        }
    }
}

do_meld : Model, U64, List(Str) -> Model
do_meld = |model, seat, texts| {
    cards = List.map(texts, parse_card)
    hand = hand_of(model, seat)
    if model.phase != "play" {
        fail(model, "draw_first")
    } else if List.any(cards, |c| c >= 52) {
        fail(model, "invalid_card")
    } else if !(List.all(cards, |c| List.contains(hand, c))) {
        fail(model, "not_in_hand")
    } else if !(valid_meld(cards)) {
        fail(model, "not_a_meld")
    } else {
        meld = arrange(cards)
        next = {
            ..model,
            melds: List.append(model.melds, meld),
            owner: List.map_with_index(model.owner, |o, c| if List.contains(cards, c) { seat } else { o }),
            hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |c| !(List.contains(cards, c)))),
            must: if List.contains(cards, model.must) { none } else { model.must },
        }
        points = List.fold(meld, 0.I64, |acc, c| acc + table_value(c, meld))
        logged = { ..log(next, "${seat_name(seat)} melds ${deck_text(meld)} for ${I64.to_str(points)}"), last_msg: "MELD ${deck_text(meld)}" }
        if List.is_empty(hand_of(logged, seat)) { end_round(logged, seat) } else { logged }
    }
}

do_lay : Model, U64, Str, Str -> Model
do_lay = |model, seat, card_text, target_text| {
    card = parse_card(card_text)
    hand = hand_of(model, seat)
    picked = RocText.digits_u64_or(target_text, 12, 0)
    target = if target_text == "" { lay_target(model.melds, card) } else if picked >= 1 { picked - 1 } else { List.len(model.melds) }
    if model.phase != "play" {
        fail(model, "draw_first")
    } else if card >= 52 {
        fail(model, "invalid_card")
    } else if !(List.contains(hand, card)) {
        fail(model, "not_in_hand")
    } else if !(extends(model.melds, target, card)) {
        fail(model, "does_not_fit")
    } else {
        meld = arrange(List.append(list_at(model.melds, target), card))
        next = {
            ..model,
            melds: RocList.replace_at(model.melds, target, meld),
            owner: RocList.replace_at(model.owner, card, seat),
            hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |c| c != card)),
            must: if card == model.must { none } else { model.must },
        }
        logged = { ..log(next, "${seat_name(seat)} lays ${card_name(card)} on meld ${U64.to_str(target + 1)}"), last_msg: "LAID ${card_name(card)} ON ${U64.to_str(target + 1)}" }
        if List.is_empty(hand_of(logged, seat)) { end_round(logged, seat) } else { logged }
    }
}

do_discard : Model, U64, Str -> Model
do_discard = |model, seat, text| {
    card = parse_card(text)
    hand = hand_of(model, seat)
    if model.phase != "play" {
        fail(model, "draw_first")
    } else if card >= 52 {
        fail(model, "invalid_card")
    } else if !(List.contains(hand, card)) {
        fail(model, "not_in_hand")
    } else if model.must < 52 {
        fail(model, "must_meld_${card_name(model.must)}")
    } else if card == model.took {
        fail(model, "cannot_discard_the_card_just_taken")
    } else {
        other = (seat + 1) % 2
        next = {
            ..model,
            pile: List.append(model.pile, card),
            hands: RocList.replace_at(model.hands, seat, List.keep_if(hand, |c| c != card)),
            phase: "draw",
            turn: other,
            took: none,
        }
        logged = { ..log(next, "${seat_name(seat)} discards ${card_name(card)}"), last_msg: "DISCARD ${card_name(card)} TURN ${seat_name(other)} draw" }
        if List.is_empty(hand_of(logged, seat)) {
            end_round(logged, seat)
        } else if List.is_empty(logged.stock) {
            end_round(logged, max_seats)
        } else {
            logged
        }
    }
}

# --- CPU and hint --------------------------------------------------------------
#
# One decision procedure serves both: `cpu` plays it out for the seat on
# turn, `hint` shows the first step to that seat. It reads only that seat's
# hand plus public facts (the pile, the melds, whose turn and phase it is,
# and the must/took cards, which came from the public pile). It never reads
# the other hand or the stock's contents, so its moves cannot leak them,
# and every move goes through `act`, keeping the canonical move list (and
# therefore snapshot/restore) exactly as a human turn would leave it.

meld_points : List(U64) -> I64
meld_points = |meld| List.fold(meld, 0.I64, |acc, c| acc + table_value(c, meld))

## Whether using `used` would strand the card just taken from the pile top
## as the whole hand, where it may not be discarded again this turn.
strands_took : List(U64), List(U64), U64 -> Bool
strands_took = |hand, used, took| {
    rest = List.keep_if(hand, |c| !(List.contains(used, c)))
    took < 52 and List.len(rest) == 1 and (List.first(rest) ?? none) == took
}

## The better of the hand's first set and first run, by points, skipping a
## meld that would strand the just-taken card.
meld_candidate : List(U64), U64 -> List(U64)
meld_candidate = |hand, took| {
    set = find_set(hand)
    straight = find_run(hand)
    set_ok = !(List.is_empty(set)) and !(strands_took(hand, set, took))
    run_ok = !(List.is_empty(straight)) and !(strands_took(hand, straight, took))
    if set_ok and run_ok {
        if meld_points(straight) > meld_points(set) { straight } else { set }
    } else if set_ok {
        set
    } else if run_ok {
        straight
    } else {
        []
    }
}

## The most valuable card that can be laid off, or `none`.
lay_choice : List(U64), List(List(U64)), U64 -> U64
lay_choice = |hand, melds, took| List.fold(hand, none, |best, c| {
    if lay_target(melds, c) < List.len(melds) and !(strands_took(hand, [c], took)) and (best >= 52 or hand_value(c) > hand_value(best)) { c } else { best }
})

## Same suit within two run places, counting the ace below the two.
run_near : U64, U64 -> Bool
run_near = |card, other| {
    a = rank(card).to_i64_wrap()
    b = rank(other).to_i64_wrap()
    gap = if a > b { a - b } else { b - a }
    suit(card) == suit(other) and (gap == 1 or gap == 2 or (rank(card) == 12 and rank(other) <= 1) or (rank(other) == 12 and rank(card) <= 1))
}

## How good a card is to throw away: worth a lot, with no pair or run
## forming around it, and not one the next seat could lay straight off.
discard_score : List(U64), List(List(U64)), U64 -> I64
discard_score = |hand, melds, card| {
    others = List.keep_if(hand, |c| c != card)
    pairs = List.len(List.keep_if(others, |c| rank(c) == rank(card)))
    nears = List.len(List.keep_if(others, |c| run_near(card, c)))
    feeds = if lay_target(melds, card) < List.len(melds) { 9.I64 } else { 0.I64 }
    hand_value(card) - pairs.to_i64_wrap() * 6 - nears.to_i64_wrap() * 3 - feeds
}

## The card to discard, never the one just taken from the pile top, or
## `none` when that card is the whole hand.
discard_choice : List(U64), List(List(U64)), U64 -> U64
discard_choice = |hand, melds, took| List.fold(hand, none, |best, c| {
    if c != took and (best >= 52 or discard_score(hand, melds, c) > discard_score(hand, melds, best)) { c } else { best }
})

## A three-card run window around `card` that the hand holds, or nothing.
run_window_meld : List(U64), U64, Bool -> List(U64)
run_window_meld = |hand, card, low| {
    o = order_of(card, low)
    List.fold([0, 1, 2], [], |found, d| {
        if !(List.is_empty(found)) or d > o {
            found
        } else {
            start = o - d
            window = List.map([start, start + 1, start + 2], |x| card_at(suit(card), x, low))
            if start + 2 <= 12 and List.all(window, |c| List.contains(hand, c)) { window } else { [] }
        }
    })
}

## How the dug-out card gets on the table this turn: in a set, in a run,
## or laid off. One of these always exists, because digging was only
## allowed when the card could be melded or laid off.
must_action : List(U64), U64, List(List(U64)) -> Str
must_action = |hand, must, melds| {
    set = List.keep_if(hand, |c| rank(c) == rank(must))
    high = run_window_meld(hand, must, Bool.False)
    low = run_window_meld(hand, must, Bool.True)
    target = lay_target(melds, must)
    if List.len(set) >= 3 {
        "meld ${deck_text(set)}"
    } else if !(List.is_empty(high)) {
        "meld ${deck_text(high)}"
    } else if !(List.is_empty(low)) {
        "meld ${deck_text(low)}"
    } else if target < List.len(melds) {
        "lay ${card_name(must)} ${U64.to_str(target + 1)}"
    } else {
        ""
    }
}

## The draw: take the pile top when it melds or lays off at once, dig up
## to three cards deep for a card that does, else draw from the stock.
take_choice : Model, List(U64) -> Str
take_choice = |model, hand| {
    n = List.len(model.pile)
    top = List.last(model.pile) ?? none
    dig = List.fold([2, 3, 4], "", |found, taken| {
        if found != "" or taken > n {
            found
        } else {
            card = at(model.pile, n - taken)
            if meldable(card, hand, model.melds) { "take ${card_name(card)}" } else { "" }
        }
    })
    if top < 52 and meldable(top, hand, model.melds) {
        "take ${card_name(top)}"
    } else if dig != "" {
        dig
    } else if !(List.is_empty(model.stock)) {
        "draw"
    } else if top < 52 {
        "take ${card_name(top)}"
    } else {
        ""
    }
}

## The next move for the seat on turn, in canonical move text, with the
## reason a hint shows. An empty move means there is no legal move.
cpu_action : Model -> { move : Str, why : Str }
cpu_action = |model| {
    hand = hand_of(model, model.turn)
    if model.phase == "done" {
        { move: "", why: "the match is over; next rematches" }
    } else if model.phase == "draw" {
        move = take_choice(model, hand)
        { move: move, why: if Str.starts_with(move, "take") { "it melds with your hand" } else { "no pile card melds yet" } }
    } else if model.must < 52 {
        { move: must_action(hand, model.must, model.melds), why: "the dug card must meld this turn" }
    } else {
        meld = meld_candidate(hand, model.took)
        lay = lay_choice(hand, model.melds, model.took)
        discard = discard_choice(hand, model.melds, model.took)
        if !(List.is_empty(meld)) {
            { move: "meld ${deck_text(meld)}", why: "points on the table beat cards in hand" }
        } else if lay < 52 {
            { move: "lay ${card_name(lay)} ${U64.to_str(lay_target(model.melds, lay) + 1)}", why: "lay it off for points" }
        } else if discard < 52 {
            { move: "discard ${card_name(discard)}", why: "least useful card to hold" }
        } else {
            { move: "", why: "no legal move" }
        }
    }
}

cpu_step : Model -> Model
cpu_step = |model| {
    if model.phase == "done" {
        model
    } else {
        choice = cpu_action(model)
        if choice.move == "" { fail(model, "no_legal_move") } else { act(model, model.turn, choice.move) }
    }
}

## Play the whole turn of the seat on turn, whoever is viewing: the viewer
## does not change, and the turn stops at the discard, the round's end, or
## the match's end. Each step draws once, shrinks the hand, or discards,
## so eighty steps always cover a turn, even after digging deep.
handle_cpu : Model -> Model
handle_cpu = |model| {
    if model.phase == "done" {
        fail(model, "game_over")
    } else {
        seat = model.turn
        start = { ..model, last_msg: "" }
        played = List.fold(RocList.indices(80), start, |m, _| {
            if m.phase == "done" or m.round != model.round or m.turn != seat or Str.starts_with(m.last_msg, "ERROR") { m } else { cpu_step(m) }
        })
        if Str.starts_with(played.last_msg, "ERROR") {
            played
        } else {
            { ..played, last_msg: "CPU ${seat_name(seat)}: ${played.last_msg}" }
        }
    }
}

# --- Scoring -------------------------------------------------------------------

## Points a seat has put on the table this round.
table_points : Model, U64 -> I64
table_points = |model, seat| List.fold(model.melds, 0.I64, |acc, meld| List.fold(meld, acc, |a, c| if at(model.owner, c) == seat { a + table_value(c, meld) } else { a }))

held_points : Model, U64 -> I64
held_points = |model, seat| List.fold(hand_of(model, seat), 0.I64, |acc, c| acc + hand_value(c))

round_points : Model, U64 -> I64
round_points = |model, seat| table_points(model, seat) - held_points(model, seat)

i_at : List(I64), U64 -> I64
i_at = |list, idx| List.get(list, idx) ?? 0

## Score the round. `out` is the seat that ran out of cards, or `max_seats`
## when the stock ran out. Deal again unless a seat has reached 500 with
## the higher score.
end_round : Model, U64 -> Model
end_round = |model, out| {
    gains = List.map(RocList.indices(2), |s| round_points(model, s))
    scores = List.map(RocList.indices(2), |s| i_at(model.scores, s) + i_at(gains, s))
    why = if out < max_seats { "${seat_name(out)} went out" } else { "the stock ran out" }
    line = List.map(RocList.indices(2), |s| "${seat_name(s)} ${I64.to_str(i_at(gains, s))} (table ${I64.to_str(table_points(model, s))}, hand ${I64.to_str(held_points(model, s))}: ${deck_text(hand_of(model, s))})")
    scored = log({ ..model, scores: scores }, "round ${U64.to_str(model.round)} ends, ${why}: ${Str.join_with(line, ", ")}; totals ${scores_text(scores)}")
    a = i_at(scores, 0)
    b = i_at(scores, 1)
    if (a >= game_target or b >= game_target) and a != b {
        winner = if a > b { 0 } else { 1 }
        done = log({ ..scored, phase: "done", winner: winner, must: none, took: none }, "${seat_name(winner)} wins ${scores_text(scores)}")
        { ..done, last_msg: "GAME ${seat_name(winner)} wins ${scores_text(scores)}" }
    } else {
        dealt = deal(scored)
        { ..dealt, last_msg: "ROUND ${U64.to_str(model.round)} ${why} ${scores_text(scores)} ${dealt.last_msg}" }
    }
}

scores_text : List(I64) -> Str
scores_text = |scores| "p1=${I64.to_str(i_at(scores, 0))} p2=${I64.to_str(i_at(scores, 1))}"

# --- Projection ----------------------------------------------------------------

meld_line : Model, U64 -> Str
meld_line = |model, idx| {
    meld = list_at(model.melds, idx)
    first_owner = at(model.owner, List.first(meld) ?? 0)
    cards = if List.all(meld, |c| at(model.owner, c) == first_owner) {
        "${deck_text(meld)} (${seat_name(first_owner)})"
    } else {
        Str.join_with(List.map(meld, |c| "${card_name(c)}/${seat_name(at(model.owner, c))}"), " ")
    }
    "${U64.to_str(idx + 1)}: ${cards}"
}

melds_text : Model -> Str
melds_text = |model| if List.is_empty(model.melds) { "(none)" } else { Str.join_with(List.map(RocList.indices(List.len(model.melds)), |i| meld_line(model, i)), "; ") }

## The goal and who is chasing it, from the public scores alone.
goal_line : Model -> Str
goal_line = |model| {
    a = i_at(model.scores, 0)
    b = i_at(model.scores, 1)
    if model.phase == "done" {
        gap = if a > b { a - b } else { b - a }
        "goal: ${I64.to_str(game_target)} reached; ${seat_name(model.winner)} wins by ${I64.to_str(gap)} (next rematches)"
    } else if a == b {
        "goal: first to ${I64.to_str(game_target)} with the higher score; tied at ${I64.to_str(a)}"
    } else {
        leader = if a > b { 0 } else { 1 }
        lead = i_at(model.scores, leader)
        gap = if a > b { a - b } else { b - a }
        "goal: first to ${I64.to_str(game_target)} with the higher score; ${seat_name(leader)} leads by ${I64.to_str(gap)}, needs ${I64.to_str(game_target - lead)} more"
    }
}

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    pile_text = if List.is_empty(model.pile) { "(empty)" } else { deck_text(model.pile) }
    public = [
        "scores: ${scores_text(model.scores)} (game ${I64.to_str(game_target)})",
        goal_line(model),
        "round ${U64.to_str(model.round)}, dealer ${seat_name(dealer_of(model.round))}",
        "discard pile, bottom to top: ${pile_text}",
        "stock: ${U64.to_str(List.len(model.stock))} cards",
        "melds: ${melds_text(model)}",
        "on the table: p1=${I64.to_str(table_points(model, 0))} p2=${I64.to_str(table_points(model, 1))}",
        "cards held: p1=${U64.to_str(List.len(hand_of(model, 0)))} p2=${U64.to_str(List.len(hand_of(model, 1)))}",
        "buttons: [draw] [cpu] [hint] [next] [help]",
    ]
    if idx >= max_seats {
        public
    } else {
        hand = hand_of(model, idx)
        prompt = if model.phase == "done" {
            ["match over: next for a rematch"]
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)} (cpu plays that turn)"]
        } else if model.phase == "draw" {
            ["your turn: draw, or take <card> from the pile (hint advises, cpu plays it)"]
        } else if model.must < 52 {
            ["you must meld ${card_name(model.must)} this turn"]
        } else {
            ["your turn: meld, lay off, then discard <card> (hint advises, cpu plays it)"]
        }
        hand_text = if List.is_empty(hand) { "(empty)" } else { deck_text(hand) }
        List.concat(List.concat(["your hand: ${hand_text}"], prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "done" { "winner=${seat_name(model.winner)}" } else { "turn=${seat_name(model.turn)}" }
    "RUMMY500 viewer=${model.viewer} round=${U64.to_str(model.round)} phase=${model.phase} ${state} ${scores_text(model.scores)}"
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
        Ui.page("Rummy 500", [
            Ui.heading(1, "Rummy 500 as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("rummy-500", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Rummy 500", root, [
        Ui.action("draw", "draw", "Draw"),
        Ui.action("cpu", "cpu", "CPU turn"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("next", "next", "Rematch"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("reset", "reset", "Reset match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: the pile, the table, counts, scores and
## the journal. No hand appears until the round is scored.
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
    { key: "app_id", value: RocJson.String("rummy-500") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "round", value: num(model.round) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.round))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "pile", value: RocJson.String(deck_text(model.pile)) },
    { key: "stock_size", value: num(List.len(model.stock)) },
    { key: "melds", value: RocJson.Array(List.map(RocList.indices(List.len(model.melds)), |i| RocJson.String(meld_line(model, i)))) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(2), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("rummy-500") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(seat_names) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { seat_name(model.winner) } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every hand is always the one the seed dealt and no snapshot can move a
## card. A move list that does not replay cleanly is refused.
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
    { key: "v", value: RocJson.String("RUMMY500-1") },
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
        seat = seat_index(arg(words, 0))
        act(model, seat, Str.join_with(List.drop_first(words, 1), " "))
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
        if RocJson.get_string_or(obj, "v", "") != "RUMMY500-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(seat_index(viewer) < max_seats or viewer == "spectator") {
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
rank_name = |card| RocText.text_of([List.get(rank_chars, rank(card)) ?? 63])

suit_name : U64 -> Str
suit_name = |st| if st == 0 { "clubs" } else if st == 1 { "diamonds" } else if st == 2 { "spades" } else { "hearts" }

card_name : U64 -> Str
card_name = |card| Cards.name_in(card, rank_chars, suit_chars)

## `QS`, `10h`, `th`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| Cards.parse_in(text, rank_chars, suit_chars) ?? 52

sort_cards : List(U64) -> List(U64)
sort_cards = |cards| List.keep_if(RocList.indices(52), |c| List.contains(cards, c))

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if List.contains(acc, c) { acc } else { List.append(acc, c) }))

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(RocList.indices(max_seats), max_seats, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| list_at(model.hands, seat)

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 0)
    Err(_) => 0
}

# --- Tests ---------------------------------------------------------------------

parse_cards : Str -> List(U64)
parse_cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 52)
}

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

test_cards : Str -> List(U64)
test_cards = |text| parse_cards(text)

## The first set of three or four in a hand, or nothing.
find_set : List(U64) -> List(U64)
find_set = |hand| List.fold(RocList.indices(13), [], |found, r| {
    same = List.keep_if(hand, |c| rank(c) == r)
    if List.is_empty(found) and List.len(same) >= 3 { same } else { found }
})

## The unbroken stretch of `st` in `hand` that starts at `start`.
run_from : List(U64), U64, Bool, U64 -> List(U64)
run_from = |hand, st, low, start| {
    walked = List.fold(RocList.indices(13), { got: [], open: Bool.True }, |acc, x| {
        if x < start or !(acc.open) {
            acc
        } else if List.contains(hand, card_at(st, x, low)) {
            { got: List.append(acc.got, card_at(st, x, low)), open: Bool.True }
        } else {
            { got: acc.got, open: Bool.False }
        }
    })
    walked.got
}

## The first run of three or more in a hand, or nothing: every suit and
## start with the ace high, then again with the ace below the two, so an
## ace-low run is found too.
find_run : List(U64) -> List(U64)
find_run = |hand| List.fold(RocList.indices(104), [], |found, k| {
    if !(List.is_empty(found)) {
        found
    } else {
        got = run_from(hand, (k % 52) / 13, k >= 52, k % 13)
        if List.len(got) >= 3 { got } else { found }
    }
})

## The card a simple player throws away: the one worth most.
worst : List(U64) -> U64
worst = |hand| List.fold(hand, none, |best, c| if best >= 52 or hand_value(c) > hand_value(best) { c } else { best })

## One move by the seat on turn, by the same procedure `cpu` and `hint`
## use, so the long-match test below exercises the shipped opponent.
bot_step : Model -> Model
bot_step = |m| cpu_step(m)

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| bot_step(m))

## Hidden cards: no card of either hand appears in the records, unless it
## was made public on the way there: still in the pile, or named in the
## journal by a public event (a pile card taken into a hand was face up
## for everyone first, and a scored round reveals both hands).
hides_hands : Model -> Bool
hides_hands = |model| {
    text = records(model)
    public = Str.join_with(List.append(model.journal, deck_text(model.pile)), " ")
    List.all(List.concat(hand_of(model, 0), hand_of(model, 1)), |c| !(Str.contains(text, card_name(c))) or Str.contains(public, card_name(c)))
}

# Cards: names round-trip and values follow the rules.
expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
expect hand_value(parse_card("AS")) == 15 and hand_value(parse_card("KD")) == 10 and hand_value(parse_card("TC")) == 10 and hand_value(parse_card("7H")) == 7 and hand_value(parse_card("2C")) == 2

# Melds: sets, runs with the ace high or low, never around the corner.
expect valid_meld(test_cards("5C 5D 5S")) and valid_meld(test_cards("5C 5D 5S 5H")) and !(valid_meld(test_cards("5C 5D")))
expect valid_meld(test_cards("QH KH AH")) and valid_meld(test_cards("AH 2H 3H")) and !(valid_meld(test_cards("KH AH 2H")))
expect !(valid_meld(test_cards("4C 5C 6D"))) and !(valid_meld(test_cards("4C 5C 7C"))) and valid_meld(test_cards("9S TS JS QS KS"))
expect arrange(test_cards("3H AH 2H")) == test_cards("AH 2H 3H") and arrange(test_cards("AH QH KH")) == test_cards("QH KH AH")
expect is_low_run(test_cards("AD 2D 3D")) and !(is_low_run(test_cards("QD KD AD")))
expect table_value(parse_card("AD"), test_cards("AD 2D 3D")) == 1 and table_value(parse_card("AD"), test_cards("QD KD AD")) == 15 and table_value(parse_card("AD"), test_cards("AD AC AS")) == 15

# Digging into the pile needs a place for the card dug out.
expect meldable(parse_card("7H"), test_cards("7C 7D 2S"), []) and meldable(parse_card("7H"), test_cards("5H 6H"), []) and meldable(parse_card("7H"), test_cards("8H 9H"), [])
expect meldable(parse_card("AH"), test_cards("2H 3H"), []) and meldable(parse_card("AH"), test_cards("QH KH"), []) and !(meldable(parse_card("AH"), test_cards("KH 2H"), []))
expect meldable(parse_card("7H"), [], [test_cards("4H 5H 6H")]) and !(meldable(parse_card("7H"), test_cards("7C 6H 9H"), [test_cards("2S 3S 4S")]))

# A deal: thirteen cards each, one upcard, twenty-five in the stock, every
# card once, and the same seed deals the same cards.
expect {
    m = init(42)
    all = List.concat(List.concat(hand_of(m, 0), hand_of(m, 1)), List.concat(m.pile, m.stock))
    List.len(hand_of(m, 0)) == 13 and List.len(hand_of(m, 1)) == 13 and List.len(m.pile) == 1 and List.len(m.stock) == 25
    and sort_cards(all) == RocList.indices(52)
    and snapshot(init(42)) == snapshot(m)
    and hand_of(init(43), 0) != hand_of(m, 0)
    and m.turn == 1 and m.phase == "draw"
}

# Illegal moves change nothing: the wrong seat, a spectator, discarding
# before drawing, a card not held, a meld that is no meld, digging for a
# card that cannot be used.
expect {
    m = run(init(42), ["as p2"])
    p1 = run(m, ["as p1", "draw"])
    spec = run(m, ["as spectator", "draw"])
    early = run(m, ["discard ${card_name(at(hand_of(m, 1), 0))}"])
    drawn = run(m, ["draw"])
    foreign = run(drawn, ["discard ${card_name(at(hand_of(m, 0), 0))}"])
    bad = run(drawn, ["meld ${deck_text(List.take_first(hand_of(drawn, 1), 3))}"])
    p1.last_msg == "ERROR: not_your_turn" and p1.hands == m.hands and p1.moves == m.moves
    and spec.last_msg == "ERROR: spectators_cannot_play"
    and early.last_msg == "ERROR: draw_first" and early.hands == m.hands
    and foreign.last_msg == "ERROR: not_in_hand"
    and (bad.last_msg == "ERROR: not_a_meld" or Str.starts_with(bad.last_msg, "MELD"))
    and run(drawn, ["draw"]).last_msg == "ERROR: already_drew"
    and ((List.first(m.pile) ?? 0) == parse_card("2C") or run(m, ["take 2C"]).last_msg == "ERROR: not_in_pile")
}

# Digging: taking a card from under others brings every card above it, and
# the turn cannot end until that card is on the table.
expect {
    m = init(7)
    base = {
        ..m,
        pile: test_cards("9C 4S KD"),
        turn: 0,
        hands: [test_cards("9D 9H 2S 3C 5D 6H 8C JC QS TD 7S AD 4H"), hand_of(m, 1)],
    }
    dug = run(base, ["take 9C"])
    stuck = run(dug, ["discard 2S"])
    melded = run(dug, ["meld 9C 9D 9H"])
    ok = run(melded, ["discard 2S"])
    no = run({ ..base, pile: test_cards("JH 4S KD") }, ["take JH"])
    dug.last_msg == "TOOK 9C 4S KD" and dug.pile == [] and dug.must == parse_card("9C") and List.len(hand_of(dug, 0)) == 16
    and stuck.last_msg == "ERROR: must_meld_9C"
    and melded.must == none and table_points(melded, 0) == 27
    and ok.turn == 1 and ok.pile == test_cards("2S")
    and no.last_msg == "ERROR: cannot_meld_JH"
}

# The top card alone may be taken freely but not thrown straight back.
expect {
    m = init(7)
    top = List.last(m.pile) ?? 0
    took = run(m, ["as p2", "take ${card_name(top)}"])
    took.must == none and took.took == top and run(took, ["discard ${card_name(top)}"]).last_msg == "ERROR: cannot_discard_the_card_just_taken"
}

# Laying off, onto a chosen meld or the first that fits, scores for the
# seat that laid the card.
expect {
    m = init(7)
    base = {
        ..m,
        phase: "play",
        turn: 0,
        melds: [test_cards("4H 5H 6H"), test_cards("7C 7D 7S")],
        owner: List.map_with_index(m.owner, |o, c| if List.contains(test_cards("4H 5H 6H 7C 7D 7S"), c) { 1 } else { o }),
        hands: [test_cards("7H 3H KD"), hand_of(m, 1)],
    }
    first = run(base, ["lay 7H"])
    chosen = run(base, ["lay 7H 2"])
    low = run(base, ["lay 3H"])
    first.melds == [test_cards("4H 5H 6H 7H"), test_cards("7C 7D 7S")] and table_points(first, 0) == 7
    and chosen.melds == [test_cards("4H 5H 6H"), test_cards("7C 7D 7S 7H")]
    and low.melds == [test_cards("3H 4H 5H 6H"), test_cards("7C 7D 7S")]
    and run(base, ["lay KD"]).last_msg == "ERROR: does_not_fit"
    and run(base, ["lay 7H 9"]).last_msg == "ERROR: does_not_fit"
}

# Going out ends the round: the table counts for each seat, the cards still
# held count against it, and a round can score below zero.
expect {
    m = init(7)
    base = {
        ..m,
        phase: "play",
        turn: 0,
        melds: [test_cards("4H 5H 6H")],
        owner: List.map_with_index(m.owner, |o, c| if List.contains(test_cards("4H 5H 6H"), c) { 1 } else { o }),
        hands: [test_cards("8C 8D 8S 2C"), test_cards("AS KS QD")],
        scores: [10, 5],
    }
    out = run(base, ["meld 8C 8D 8S", "discard 2C"])
    out.round == m.round + 1 and out.scores == [34, -15] and out.phase == "draw"
    and List.any(out.journal, |l| Str.contains(l, "p1 went out"))
}

# Reaching 500 with the higher score wins; a tie plays on.
expect {
    m = init(7)
    base = { ..m, phase: "play", turn: 0, hands: [test_cards("8C 8D 8S 2C"), test_cards("AS")], scores: [480, 300] }
    won = run(base, ["meld 8C 8D 8S", "discard 2C"])
    tie = run({ ..base, scores: [476, 515] }, ["meld 8C 8D 8S", "discard 2C"])
    won.phase == "done" and won.winner == 0 and won.scores == [504, 285] and Str.starts_with(won.last_msg, "GAME p1 wins")
    and run(won, ["draw"]).last_msg == "ERROR: game_over"
    and tie.phase == "draw" and tie.scores == [500, 500] and tie.winner == max_seats
}

# The stock running out ends the round after that turn's discard.
expect {
    m = init(7)
    last = { ..m, stock: List.take_first(m.stock, 1), turn: 0 }
    ended = run(last, ["draw", "discard ${card_name(worst(hand_of(run(last, ["draw"]), 0)))}"])
    ended.round == m.round + 1 and List.any(ended.journal, |l| Str.contains(l, "the stock ran out"))
}

# A whole match between two simple players reaches a winner at 500, the
# hands never show up in the records, and snapshot and restore keep the
# game at every step of the first round and at the end.
expect {
    first = List.fold(RocList.indices(40), [init(42)], |acc, _| List.append(acc, bot_step(List.last(acc) ?? init(42))))
    last = bot_steps(init(42), 4000)
    a = i_at(last.scores, 0)
    b = i_at(last.scores, 1)
    List.all(first, |s| snapshot(restore(snapshot(s))) == snapshot(s))
    and List.all(first, hides_hands)
    and last.phase == "done" and (a >= 500 or b >= 500) and i_at(last.scores, last.winner) == (if a > b { a } else { b })
    and snapshot(restore(snapshot(last))) == snapshot(last)
    and records(restore(snapshot(last))) == records(last)
}

# Restore refuses a move list that does not replay and anything else.
expect {
    m = bot_steps(init(42), 6)
    forged = snapshot({ ..m, moves: RocList.replace_at(m.moves, 0, "p2 discard AS") })
    snapshot(restore(forged)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Commands: help, viewers, new matches and unknown words.
expect {
    m = init(42)
    Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS:")
    and run(m, ["as p3"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and Str.starts_with(run(m, ["new 5"]).last_msg, "NEW match DEAL round 1")
    and run(m, ["fly"]).last_msg == "ERROR: unknown_command fly"
    and Str.contains(stdio_view(m), "your hand: ")
    and !(Str.contains(stdio_view(run(m, ["as spectator"])), "your hand"))
    and Str.contains(view(m), "Rummy 500")
    and run(m, ["usage"]).last_msg == run(m, ["help"]).last_msg
    and Str.contains(run(m, ["help"]).last_msg, "reset")
    and update(run(m, ["as spectator", "draw"]), 1, "reset") == m
    and Str.contains(view(m), "\"reset\"")
}

# CPU, hint, buttons and the goal line: cpu plays the turn seat's whole
# turn without changing the viewer, hint advises only that seat, and no
# card of the turn seat's hand reaches another viewer through a hint.
expect {
    m = init(42)
    cpued = run(m, ["cpu"])
    hinted = run(m, ["as p2", "hint"])
    leak = run(m, ["hint"])
    spec = run(m, ["as spectator", "hint"])
    Str.starts_with(cpued.last_msg, "CPU p2:") and cpued.viewer == "p1"
    and (cpued.turn == 0 or cpued.round != m.round or cpued.phase == "done")
    and !(List.is_empty(cpued.moves)) and List.all(cpued.moves, |mv| Str.starts_with(mv, "p2 "))
    and snapshot(restore(snapshot(cpued))) == snapshot(cpued)
    and Str.starts_with(hinted.last_msg, "HINT p2:") and hinted.hands == m.hands and hinted.moves == m.moves
    and leak.last_msg == "ERROR: hint_only_for_seat_on_turn"
    and spec.last_msg == "ERROR: hint_only_for_seat_on_turn"
    and List.all(hand_of(m, 1), |c| !(Str.contains(leak.last_msg, card_name(c))))
    and Str.contains(view(m), "\"cpu\"") and Str.contains(view(m), "\"hint\"") and Str.contains(view(m), "\"next\"")
    and Str.contains(stdio_view(m), "buttons:")
    and List.any(projection(m, "spectator"), |l| Str.contains(l, "goal:"))
    and Str.contains(run(m, ["help"]).last_msg, "cpu") and Str.contains(run(m, ["help"]).last_msg, "next")
}

# CPU and hint decisions depend only on the turn seat's hand and public
# facts: changing the other hand and the stock's contents changes neither.
# The stock is rotated, not emptied: its size is public, and an empty stock
# would legitimately end the round on the discard, changing the message.
expect {
    m = init(7)
    base = { ..m, phase: "play", turn: 0, pile: [], melds: [], hands: [test_cards("8C 8D 8S 2C KD"), test_cards("AS KS QD")], took: none, must: none }
    variant = { ..base, stock: List.concat(List.drop_first(base.stock, 1), List.take_first(base.stock, 1)), hands: [hand_of(base, 0), test_cards("3C 4D 5S")] }
    cpued = run(base, ["cpu"])
    cpued_v = run(variant, ["cpu"])
    hinted = run(base, ["hint"])
    cpued.turn == 1 and table_points(cpued, 0) == 24
    and cpued.moves == cpued_v.moves and cpued.last_msg == cpued_v.last_msg
    and hinted.last_msg == "HINT p1: meld 8C 8D 8S - points on the table beat cards in hand"
    and hinted.last_msg == run(variant, ["hint"]).last_msg
}

# Digging: hint and cpu dig for a card that melds, meld it that turn, and
# pass; a meld that would strand the just-taken card is skipped instead.
expect {
    m = init(7)
    dig = { ..m, phase: "draw", turn: 0, pile: test_cards("8H 3C KD"), melds: [], hands: [test_cards("8C 8D 2S 5C 6D 9S JC QS TD 7S AD 4H 3D"), hand_of(m, 1)] }
    cpued = run(dig, ["cpu"])
    took_base = { ..m, phase: "play", turn: 0, pile: [], melds: [], hands: [test_cards("8C 8D 8S QS"), hand_of(m, 1)], took: parse_card("QS"), must: none }
    took_cpu = run(took_base, ["cpu"])
    Str.contains(run(dig, ["hint"]).last_msg, "take 8H")
    and cpued.turn == 1 and cpued.must == none and table_points(cpued, 0) == 24
    and !(Str.contains(cpued.last_msg, "ERROR"))
    and took_cpu.turn == 1 and !(Str.contains(took_cpu.last_msg, "ERROR"))
    and (List.last(took_cpu.pile) ?? none) == parse_card("8C")
    and find_run(test_cards("AH 2H 3H 9C")) == test_cards("AH 2H 3H")
}

# Next rematches only after the match, the goal line names the leader,
# a legacy snapshot still replays, and cpu alone can finish a match.
expect {
    m = init(42)
    done = { ..m, phase: "done", winner: 0, scores: [504, 285] }
    nxt = run(done, ["next"])
    early = run(m, ["next"])
    goal = projection({ ..m, scores: [320, 283] }, "spectator")
    tied = projection({ ..m, scores: [500, 500] }, "spectator")
    legacy = restore("{\"v\":\"RUMMY500-1\",\"seed\":42,\"moves\":[\"p2 draw\"],\"viewer\":\"p1\",\"steps\":1,\"last_msg\":\"\"}")
    cpu_match = List.fold(RocList.indices(900), init(42), |acc, _| update(acc, 1, "cpu"))
    nxt.phase == "draw" and nxt.scores == [0, 0] and nxt.round == 1 and nxt.seed == 43 and nxt.viewer == m.viewer
    and Str.starts_with(nxt.last_msg, "NEXT match DEAL round 1")
    and snapshot(restore(snapshot(nxt))) == snapshot(nxt)
    and early.last_msg == "ERROR: match_in_progress" and early.hands == m.hands
    and run(done, ["cpu"]).last_msg == "ERROR: game_over"
    and run(done, ["hint"]).last_msg == "ERROR: game_over"
    and List.any(goal, |l| Str.contains(l, "p1 leads by 37, needs 180 more"))
    and List.any(tied, |l| Str.contains(l, "tied at 500"))
    and legacy.moves == ["p2 draw"] and legacy.phase == "play" and legacy.turn == 1
    and cpu_match.phase == "done" and i_at(cpu_match.scores, cpu_match.winner) >= 500
    and snapshot(restore(snapshot(cpu_match))) == snapshot(cpu_match)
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
