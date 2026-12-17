import lib.Ui
import lib.Line
import lib.RocJson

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
    blank = {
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
        List.keep_if(List.map(seq(13), |o| card_at(st, o, low)), |c| holds(cards, c))
    } else {
        sort_cards(cards)
    }
}

## Whether `card` may join meld `idx` on the table.
extends : List(List(U64)), U64, U64 -> Bool
extends = |melds, idx, card| idx < List.len(melds) and valid_meld(List.append(list_at(melds, idx), card))

lay_target : List(List(U64)), U64 -> U64
lay_target = |melds, card| List.fold(seq(List.len(melds)), List.len(melds), |found, i| if found == List.len(melds) and extends(melds, i, card) { i } else { found })

## Three cards in a row of one suit around `card`, two of them from `pool`.
run_window_ok : U64, List(U64), Bool, U64 -> Bool
run_window_ok = |card, pool, low, start| {
    o = order_of(card, low)
    start + 2 <= 12 and List.all([start, start + 1, start + 2], |x| x == o or holds(pool, card_at(suit(card), x, low)))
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
shuffled = |seed, round| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + round * 40503 + 501) }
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
    hands = List.map(seq(2), |s| sort_cards(List.map(List.keep_if(seq(26), |k| (lead + k) % 2 == s), |k| List.get(deck, k) ?? 0)))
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
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "draw" => act(model, acting_seat(model), "draw")
        "take" => act(model, acting_seat(model), "take ${arg(cmd.args, 0)}")
        "meld" => act(model, acting_seat(model), Str.join_with(List.prepend(cmd.args, "meld"), " "))
        "lay" => act(model, acting_seat(model), Str.join_with(List.prepend(cmd.args, "lay"), " "))
        "discard" => act(model, acting_seat(model), "discard ${arg(cmd.args, 0)}")
        "new" => handle_new(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE rummy-500" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|spectator | draw | take <card> | meld <card> <card> <card>... | lay <card> [meld number] | discard <card> | new <seed> | quit. Cards are rank then suit: AC, 10D or TD, QS, 5H"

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
    seed = parse_u64_or(text, 0)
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
                hands: put_at(model.hands, seat, sort_cards(List.append(hand_of(model, seat), card))),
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
    idx = List.fold(seq(n), n, |found, i| if (List.get(model.pile, i) ?? none) == card { i } else { found })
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
                hands: put_at(model.hands, seat, hand),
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
    } else if !(List.all(cards, |c| holds(hand, c))) {
        fail(model, "not_in_hand")
    } else if !(valid_meld(cards)) {
        fail(model, "not_a_meld")
    } else {
        meld = arrange(cards)
        next = {
            ..model,
            melds: List.append(model.melds, meld),
            owner: List.map_with_index(model.owner, |o, c| if holds(cards, c) { seat } else { o }),
            hands: put_at(model.hands, seat, List.keep_if(hand, |c| !(holds(cards, c)))),
            must: if holds(cards, model.must) { none } else { model.must },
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
    picked = parse_u64_or(target_text, 0)
    target = if target_text == "" { lay_target(model.melds, card) } else if picked >= 1 { picked - 1 } else { List.len(model.melds) }
    if model.phase != "play" {
        fail(model, "draw_first")
    } else if card >= 52 {
        fail(model, "invalid_card")
    } else if !(holds(hand, card)) {
        fail(model, "not_in_hand")
    } else if !(extends(model.melds, target, card)) {
        fail(model, "does_not_fit")
    } else {
        meld = arrange(List.append(list_at(model.melds, target), card))
        next = {
            ..model,
            melds: put_at(model.melds, target, meld),
            owner: put_at(model.owner, card, seat),
            hands: put_at(model.hands, seat, List.keep_if(hand, |c| c != card)),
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
    } else if !(holds(hand, card)) {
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
            hands: put_at(model.hands, seat, List.keep_if(hand, |c| c != card)),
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
    gains = List.map(seq(2), |s| round_points(model, s))
    scores = List.map(seq(2), |s| i_at(model.scores, s) + i_at(gains, s))
    why = if out < max_seats { "${seat_name(out)} went out" } else { "the stock ran out" }
    line = List.map(seq(2), |s| "${seat_name(s)} ${I64.to_str(i_at(gains, s))} (table ${I64.to_str(table_points(model, s))}, hand ${I64.to_str(held_points(model, s))}: ${deck_text(hand_of(model, s))})")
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
melds_text = |model| if List.is_empty(model.melds) { "(none)" } else { Str.join_with(List.map(seq(List.len(model.melds)), |i| meld_line(model, i)), "; ") }

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    pile_text = if List.is_empty(model.pile) { "(empty)" } else { deck_text(model.pile) }
    public = [
        "scores: ${scores_text(model.scores)} (game ${I64.to_str(game_target)})",
        "round ${U64.to_str(model.round)}, dealer ${seat_name(dealer_of(model.round))}",
        "discard pile, bottom to top: ${pile_text}",
        "stock: ${U64.to_str(List.len(model.stock))} cards",
        "melds: ${melds_text(model)}",
        "on the table: p1=${I64.to_str(table_points(model, 0))} p2=${I64.to_str(table_points(model, 1))}",
        "cards held: p1=${U64.to_str(List.len(hand_of(model, 0)))} p2=${U64.to_str(List.len(hand_of(model, 1)))}",
    ]
    if idx >= max_seats {
        public
    } else {
        hand = hand_of(model, idx)
        prompt = if model.phase == "done" {
            []
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.phase == "draw" {
            ["your turn: draw, or take <card> from the pile"]
        } else if model.must < 52 {
            ["you must meld ${card_name(model.must)} this turn"]
        } else {
            ["your turn: meld, lay off, then discard <card>"]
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

## Records carry only public facts: the pile, the table, counts, scores and
## the journal. No hand appears until the round is scored.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("rummy-500") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "round", value: num(model.round) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.round))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "pile", value: RocJson.String(deck_text(model.pile)) },
    { key: "stock_size", value: num(List.len(model.stock)) },
    { key: "melds", value: RocJson.Array(List.map(seq(List.len(model.melds)), |i| RocJson.String(meld_line(model, i)))) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(2), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("rummy-500") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seat_names, |s| RocJson.String(s))) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { seat_name(model.winner) } else { "in_progress" }) },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every hand is always the one the seed dealt and no snapshot can move a
## card. A move list that does not replay cleanly is refused.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("RUMMY500-1") },
    { key: "seed", value: num(model.seed) },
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
        seat = seat_index(arg(words, 0))
        act(model, seat, Str.join_with(List.drop_first(words, 1), " "))
    }
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "RUMMY500-1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            viewer = json_str_or(obj, "viewer", "p1")
            moves = List.map(json_array(obj, "moves"), json_as_str)
            steps = json_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(seat_index(viewer) < max_seats or viewer == "spectator") {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: json_str_or(obj, "last_msg", "") }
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

# --- Tests ---------------------------------------------------------------------

parse_cards : Str -> List(U64)
parse_cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 52)
}

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

cards : Str -> List(U64)
cards = |text| parse_cards(text)

## The first set of three or four in a hand, or nothing.
find_set : List(U64) -> List(U64)
find_set = |hand| List.fold(seq(13), [], |found, r| {
    same = List.keep_if(hand, |c| rank(c) == r)
    if List.is_empty(found) and List.len(same) >= 3 { same } else { found }
})

## The unbroken stretch of `st` in `hand` that starts at `start`.
run_from : List(U64), U64, Bool, U64 -> List(U64)
run_from = |hand, st, low, start| {
    walked = List.fold(seq(13), { got: [], open: Bool.True }, |acc, x| {
        if x < start or !(acc.open) {
            acc
        } else if holds(hand, card_at(st, x, low)) {
            { got: List.append(acc.got, card_at(st, x, low)), open: Bool.True }
        } else {
            { got: acc.got, open: Bool.False }
        }
    })
    walked.got
}

## The first run of three or more in a hand, or nothing.
find_run : List(U64) -> List(U64)
find_run = |hand| List.fold(seq(52), [], |found, k| {
    if !(List.is_empty(found)) {
        found
    } else {
        got = run_from(hand, k / 13, k % 13 == 12, k % 13)
        if List.len(got) >= 3 { got } else { found }
    }
})

## The card a simple player throws away: the one worth most.
worst : List(U64) -> U64
worst = |hand| List.fold(hand, none, |best, c| if best >= 52 or hand_value(c) > hand_value(best) { c } else { best })

## One move by the seat on turn: draw from the stock, meld a set or a run,
## lay a card off, or discard the card worth most.
bot_step : Model -> Model
bot_step = |m| {
    s = m.turn
    who = seat_name(s)
    if m.phase == "done" {
        m
    } else if m.phase == "draw" {
        run(m, ["as ${who}", "draw"])
    } else {
        hand = hand_of(m, s)
        set = find_set(hand)
        straight = find_run(hand)
        layable = List.keep_if(hand, |c| lay_target(m.melds, c) < List.len(m.melds))
        if !(List.is_empty(set)) {
            run(m, ["as ${who}", "meld ${deck_text(set)}"])
        } else if !(List.is_empty(straight)) {
            run(m, ["as ${who}", "meld ${deck_text(straight)}"])
        } else if !(List.is_empty(layable)) {
            run(m, ["as ${who}", "lay ${card_name(List.first(layable) ?? 0)}"])
        } else {
            run(m, ["as ${who}", "discard ${card_name(worst(hand))}"])
        }
    }
}

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(seq(count), model, |m, _| bot_step(m))

## Hidden cards: no card of either hand appears in the records.
hides_hands : Model -> Bool
hides_hands = |model| {
    text = records(model)
    List.all(List.concat(hand_of(model, 0), hand_of(model, 1)), |c| !(Str.contains(text, card_name(c))) or List.any(model.pile, |p| p == c))
}

# Cards: names round-trip and values follow the rules.
expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
expect hand_value(parse_card("AS")) == 15 and hand_value(parse_card("KD")) == 10 and hand_value(parse_card("TC")) == 10 and hand_value(parse_card("7H")) == 7 and hand_value(parse_card("2C")) == 2

# Melds: sets, runs with the ace high or low, never around the corner.
expect valid_meld(cards("5C 5D 5S")) and valid_meld(cards("5C 5D 5S 5H")) and !(valid_meld(cards("5C 5D")))
expect valid_meld(cards("QH KH AH")) and valid_meld(cards("AH 2H 3H")) and !(valid_meld(cards("KH AH 2H")))
expect !(valid_meld(cards("4C 5C 6D"))) and !(valid_meld(cards("4C 5C 7C"))) and valid_meld(cards("9S TS JS QS KS"))
expect arrange(cards("3H AH 2H")) == cards("AH 2H 3H") and arrange(cards("AH QH KH")) == cards("QH KH AH")
expect is_low_run(cards("AD 2D 3D")) and !(is_low_run(cards("QD KD AD")))
expect table_value(parse_card("AD"), cards("AD 2D 3D")) == 1 and table_value(parse_card("AD"), cards("QD KD AD")) == 15 and table_value(parse_card("AD"), cards("AD AC AS")) == 15

# Digging into the pile needs a place for the card dug out.
expect meldable(parse_card("7H"), cards("7C 7D 2S"), []) and meldable(parse_card("7H"), cards("5H 6H"), []) and meldable(parse_card("7H"), cards("8H 9H"), [])
expect meldable(parse_card("AH"), cards("2H 3H"), []) and meldable(parse_card("AH"), cards("QH KH"), []) and !(meldable(parse_card("AH"), cards("KH 2H"), []))
expect meldable(parse_card("7H"), [], [cards("4H 5H 6H")]) and !(meldable(parse_card("7H"), cards("7C 6H 9H"), [cards("2S 3S 4S")]))

# A deal: thirteen cards each, one upcard, twenty-five in the stock, every
# card once, and the same seed deals the same cards.
expect {
    m = init(42)
    all = List.concat(List.concat(hand_of(m, 0), hand_of(m, 1)), List.concat(m.pile, m.stock))
    List.len(hand_of(m, 0)) == 13 and List.len(hand_of(m, 1)) == 13 and List.len(m.pile) == 1 and List.len(m.stock) == 25
    and sort_cards(all) == seq(52)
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
        pile: cards("9C 4S KD"),
        turn: 0,
        hands: [cards("9D 9H 2S 3C 5D 6H 8C JC QS TD 7S AD 4H"), hand_of(m, 1)],
    }
    dug = run(base, ["take 9C"])
    stuck = run(dug, ["discard 2S"])
    melded = run(dug, ["meld 9C 9D 9H"])
    ok = run(melded, ["discard 2S"])
    no = run({ ..base, pile: cards("JH 4S KD") }, ["take JH"])
    dug.last_msg == "TOOK 9C 4S KD" and dug.pile == [] and dug.must == parse_card("9C") and List.len(hand_of(dug, 0)) == 16
    and stuck.last_msg == "ERROR: must_meld_9C"
    and melded.must == none and table_points(melded, 0) == 27
    and ok.turn == 1 and ok.pile == cards("2S")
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
        melds: [cards("4H 5H 6H"), cards("7C 7D 7S")],
        owner: List.map_with_index(m.owner, |o, c| if holds(cards("4H 5H 6H 7C 7D 7S"), c) { 1 } else { o }),
        hands: [cards("7H 3H KD"), hand_of(m, 1)],
    }
    first = run(base, ["lay 7H"])
    chosen = run(base, ["lay 7H 2"])
    low = run(base, ["lay 3H"])
    first.melds == [cards("4H 5H 6H 7H"), cards("7C 7D 7S")] and table_points(first, 0) == 7
    and chosen.melds == [cards("4H 5H 6H"), cards("7C 7D 7S 7H")]
    and low.melds == [cards("3H 4H 5H 6H"), cards("7C 7D 7S")]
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
        melds: [cards("4H 5H 6H")],
        owner: List.map_with_index(m.owner, |o, c| if holds(cards("4H 5H 6H"), c) { 1 } else { o }),
        hands: [cards("8C 8D 8S 2C"), cards("AS KS QD")],
        scores: [10, 5],
    }
    out = run(base, ["meld 8C 8D 8S", "discard 2C"])
    out.round == m.round + 1 and out.scores == [34, -15] and out.phase == "draw"
    and List.any(out.journal, |l| Str.contains(l, "p1 went out"))
}

# Reaching 500 with the higher score wins; a tie plays on.
expect {
    m = init(7)
    base = { ..m, phase: "play", turn: 0, hands: [cards("8C 8D 8S 2C"), cards("AS")], scores: [480, 300] }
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
    first = List.fold(seq(40), [init(42)], |acc, _| List.append(acc, bot_step(List.last(acc) ?? init(42))))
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
    forged = snapshot({ ..m, moves: put_at(m.moves, 0, "p2 discard AS") })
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
}
