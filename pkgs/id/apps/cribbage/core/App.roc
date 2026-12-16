import lib.Ui
import lib.Line
import lib.RocJson

## cribbage: two-seat Cribbage to 121 with per-viewer hands, a hidden crib,
## pegging to 31, hand and crib counting, a committed shuffle and a
## post-hand reveal.
##
## Pure and deterministic: the deck is shuffled from the match seed and the
## hand number, never from a clock, so the same commands give the same game
## on every platform.
##
## - Seats `p1` and `p2` each get six cards and lay away two to the
##   dealer's crib. The deal alternates, starting with `p1`.
## - The next card of the deck is cut as the starter. A jack scores two for
##   the dealer (his heels).
## - Pegging: starting with the non-dealer, seats play cards in turn,
##   keeping the running count at 31 or below. Fifteen and 31 score two;
##   pairs score 2, 6 or 12; a run of three or more scores its length. A
##   seat that cannot play says go, which is automatic here: the other seat
##   plays on, and when neither can, the last to play scores one and the
##   count starts again.
## - The show: the non-dealer's hand, then the dealer's hand, then the crib
##   are counted with the starter: fifteens two each, pairs two each, runs
##   their length, a flush four (five with the starter, and only five in
##   the crib), and one for the jack of the starter's suit (nobs).
## - The first seat to 121 wins at once, mid-hand included. A loser below
##   91 is skunked.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; the crib stays hidden until the show; a
##   spectator sees no hand. Records carry no hidden card.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    hand_no : U64,
    deck : List(U64),
    commit : Str,
    dealt : List(List(U64)),
    kept : List(List(U64)),
    hands : List(List(U64)),
    crib : List(U64),
    phase : Str,
    turn : U64,
    count : U64,
    sequence : List(Play),
    pegged : List(Play),
    last_player : U64,
    scores : List(U64),
    winner : U64,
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
seat_names = ["p1", "p2"]

max_seats : U64
max_seats = 2

game_target : U64
game_target = 121

skunk_line : U64
skunk_line = 91

max_journal : U64
max_journal = 200

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        seed: seed,
        hand_no: 0,
        deck: [],
        commit: "",
        dealt: [[], []],
        kept: [[], []],
        hands: [[], []],
        crib: [],
        phase: "discard",
        turn: 1,
        count: 0,
        sequence: [],
        pegged: [],
        last_player: 0,
        scores: [0, 0],
        winner: max_seats,
        viewer: viewer,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Card values ---------------------------------------------------------------

## Cribbage rank: ace 1 up to king 13.
crib_rank : U64 -> U64
crib_rank = |card| if rank(card) == 12 { 1 } else { rank(card) + 2 }

## Counting value: ace 1, two to ten face value, court cards 10.
pip : U64 -> U64
pip = |card| {
    r = crib_rank(card)
    if r > 10 { 10 } else { r }
}

# --- Dealing -----------------------------------------------------------------

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 47) }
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
commitment = |hand_no, cards| sha256_hex(Str.to_utf8("cribbage hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## `p1` deals the first hand, then the deal alternates.
dealer_of : U64 -> U64
dealer_of = |hand_no| (hand_no + 1) % 2

## The non-dealer.
pone_of : U64 -> U64
pone_of = |hand_no| hand_no % 2

## The starter is the thirteenth card of the deck, cut once both seats have
## laid away to the crib.
starter : Model -> U64
starter = |model| if model.phase == "discard" { 52 } else { List.get(model.deck, 12) ?? 52 }

## Deal the next hand: six cards each, alternately, starting with the
## non-dealer.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    pone = pone_of(hand_no)
    dealt = List.map(seq(2), |s| sort_cards(List.map(List.keep_if(seq(12), |k| (pone + k) % 2 == s), |k| List.get(deck, k) ?? 0)))
    commit = commitment(hand_no, deck)
    base = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commit,
        dealt: dealt,
        kept: [[], []],
        hands: dealt,
        crib: [],
        phase: "discard",
        turn: pone,
        count: 0,
        sequence: [],
        pegged: [],
        last_player: dealer_of(hand_no),
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(dealer_of(hand_no))}, deck commitment ${commit}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} dealer ${seat_name(dealer_of(hand_no))} DISCARD two each to ${seat_name(dealer_of(hand_no))}'s crib" }
}

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "discard" => handle_discard(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "play" => handle_play(model, arg(cmd.args, 0))
        "go" => { ..model, last_msg: "ERROR: go_is_automatic" }
        "new" => handle_new(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE cribbage" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|spectator | discard <card> <card> | play <card> | new <seed> | quit. Go is automatic. Cards are rank then suit: AC, 10D or TD, QS, 5H"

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

# --- Laying away ---------------------------------------------------------------

handle_discard : Model, Str, Str -> Model
handle_discard = |model, a_text, b_text| {
    seat = acting_seat(model)
    a = parse_card(a_text)
    b = parse_card(b_text)
    hand = hand_of(model, seat)
    if seat >= max_seats {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "discard" {
        { ..model, last_msg: "ERROR: not_discarding" }
    } else if !(List.is_empty(list_at(model.kept, seat))) {
        { ..model, last_msg: "ERROR: already_discarded" }
    } else if a >= 52 or b >= 52 or a == b {
        { ..model, last_msg: "ERROR: name_two_different_cards" }
    } else if !(holds(hand, a)) or !(holds(hand, b)) {
        { ..model, last_msg: "ERROR: not_in_hand" }
    } else {
        rest = List.keep_if(hand, |c| c != a and c != b)
        laid = log(
            { ..model, kept: put_at(model.kept, seat, rest), hands: put_at(model.hands, seat, rest), crib: sort_cards(List.concat(model.crib, [a, b])) },
            "${seat_name(seat)} lays away two cards",
        )
        if List.len(laid.crib) == 4 {
            cut(laid)
        } else {
            { ..laid, last_msg: "DISCARD ${seat_name(seat)} WAIT ${seat_name(1 - seat)}" }
        }
    }
}

## Cut the starter and start the pegging with the non-dealer.
cut : Model -> Model
cut = |model| {
    pegging = { ..model, phase: "peg", turn: pone_of(model.hand_no), count: 0, sequence: [] }
    up = starter(pegging)
    dealer = dealer_of(model.hand_no)
    logged = log(pegging, "starter ${card_name(up)}")
    heels = if crib_rank(up) == 11 { award(logged, dealer, 2, "his heels") } else { logged }
    if heels.phase == "over" {
        heels
    } else {
        heels_note = if crib_rank(up) == 11 { " his heels ${seat_name(dealer)} +2" } else { "" }
        { ..heels, last_msg: "CUT ${card_name(up)}${heels_note} PLAY ${seat_name(heels.turn)} leads" }
    }
}

# --- Scoring -------------------------------------------------------------------

## Add points for a seat and end the game the moment it reaches 121.
award : Model, U64, U64, Str -> Model
award = |model, seat, points, why| {
    if points == 0 or model.phase == "over" {
        model
    } else {
        total = at(model.scores, seat) + points
        scored = log({ ..model, scores: put_at(model.scores, seat, total) }, "${seat_name(seat)} +${U64.to_str(points)} ${why} (${U64.to_str(total)})")
        if total >= game_target { finish(scored, seat) } else { scored }
    }
}

finish : Model, U64 -> Model
finish = |model, seat| {
    loser = at(model.scores, 1 - seat)
    skunk = if loser < skunk_line { " skunk" } else { "" }
    over = reveal({ ..model, phase: "over", winner: seat })
    logged = log(over, "game over, ${seat_name(seat)} won ${scores_text(over.scores)}${skunk}")
    { ..logged, last_msg: "OVER ${seat_name(seat)} won ${scores_text(over.scores)}${skunk}" }
}

## The journal's reveal of the hand: the deck checked against its
## commitment and both original hands.
reveal : Model -> Model
reveal = |model| {
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    lines = List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], List.map(seq(2), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}"))
    List.fold(lines, model, |acc, line| log(acc, line))
}

scores_text : List(U64) -> Str
scores_text = |scores| "p1=${U64.to_str(at(scores, 0))} p2=${U64.to_str(at(scores, 1))}"

## Points for the card just played in pegging, given the run of play since
## the count last started and the new count.
peg_points : List(U64), U64 -> { points : U64, why : Str }
peg_points = |cards, count| {
    last_rank = crib_rank(List.last(cards) ?? 0)
    n = List.len(cards)
    same = List.fold(seq(n), { n: 0, open: Bool.True }, |acc, i| if acc.open and crib_rank(List.get(cards, n - 1 - i) ?? 0) == last_rank { { n: acc.n + 1, open: Bool.True } } else { { n: acc.n, open: Bool.False } }).n
    pair_points = if same == 2 { 2 } else if same == 3 { 6 } else if same >= 4 { 12 } else { 0 }
    run_len = List.fold(seq(n + 1), 0, |best, len| if len >= 3 and is_run(List.take_last(cards, len)) { len } else { best })
    parts = [
        { points: if count == 15 { 2 } else { 0 }, why: "fifteen" },
        { points: if count == 31 { 2 } else { 0 }, why: "thirty-one" },
        { points: pair_points, why: if same == 2 { "pair" } else if same == 3 { "pair royal" } else { "double pair royal" } },
        { points: run_len, why: "run of ${U64.to_str(run_len)}" },
    ]
    scoring = List.keep_if(parts, |p| p.points > 0)
    { points: List.fold(scoring, 0, |acc, p| acc + p.points), why: Str.join_with(List.map(scoring, |p| p.why), ", ") }
}

## Whether the cards have distinct ranks that make a sequence.
is_run : List(U64) -> Bool
is_run = |cards| {
    ranks = List.map(cards, crib_rank)
    lo = List.fold(ranks, 14, |acc, r| if r < acc { r } else { acc })
    hi = List.fold(ranks, 0, |acc, r| if r > acc { r } else { acc })
    n = List.len(ranks)
    n >= 3 and distinct(ranks) == n and hi - lo + 1 == n
}

## The count of a hand of four with the starter; a crib scores a flush only
## when all five cards share a suit.
score_hand : List(U64), U64, Bool -> { points : U64, note : Str }
score_hand = |cards, up, is_crib| {
    all = List.append(cards, up)
    bits = [1, 2, 4, 8, 16]
    subset = |mask| List.fold(seq(5), [], |acc, i| if U64.bitwise_and(mask, List.get(bits, i) ?? 0) != 0 { List.append(acc, List.get(all, i) ?? 0) } else { acc })
    subsets = List.map(List.map(seq(31), |m| m + 1), subset)
    fifteens = List.len(List.keep_if(subsets, |s| List.fold(s, 0.U64, |acc, c| acc + pip(c)) == 15.U64)) * 2
    pairs = List.len(List.keep_if(subsets, |s| List.len(s) == 2 and crib_rank(List.get(s, 0) ?? 0) == crib_rank(List.get(s, 1) ?? 0))) * 2
    runs = List.fold([5, 4, 3], 0, |best, size| if best > 0 { best } else { List.len(List.keep_if(subsets, |s| List.len(s) == size and is_run(s))) * size })
    first_suit = suit(List.first(cards) ?? 0)
    four_flush = List.all(cards, |c| suit(c) == first_suit)
    flush = if four_flush and suit(up) == first_suit { 5 } else if four_flush and !is_crib { 4 } else { 0 }
    nobs = if List.any(cards, |c| crib_rank(c) == 11 and suit(c) == suit(up)) { 1 } else { 0 }
    parts = [{ n: fifteens, w: "fifteens" }, { n: pairs, w: "pairs" }, { n: runs, w: "runs" }, { n: flush, w: "flush" }, { n: nobs, w: "nobs" }]
    shown = List.keep_if(parts, |p| p.n > 0)
    note = if List.is_empty(shown) { "nineteen" } else { Str.join_with(List.map(shown, |p| "${p.w} ${U64.to_str(p.n)}"), ", ") }
    { points: List.fold(parts, 0, |acc, p| acc + p.n), note: note }
}

# --- Pegging ---------------------------------------------------------------------

can_play : Model, U64 -> Bool
can_play = |model, seat| List.any(hand_of(model, seat), |c| model.count + pip(c) <= 31)

legal_cards : Model, U64 -> List(U64)
legal_cards = |model, seat| if model.phase == "peg" and model.turn == seat { List.keep_if(hand_of(model, seat), |c| model.count + pip(c) <= 31) } else { [] }

handle_play : Model, Str -> Model
handle_play = |model, text| {
    card = parse_card(text)
    seat = acting_seat(model)
    if seat >= max_seats {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "peg" {
        { ..model, last_msg: "ERROR: not_pegging" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else if card >= 52 {
        { ..model, last_msg: "ERROR: invalid_card" }
    } else if !(holds(hand_of(model, seat), card)) {
        { ..model, last_msg: "ERROR: not_in_hand" }
    } else if model.count + pip(card) > 31 {
        { ..model, last_msg: "ERROR: count_over_31" }
    } else {
        count = model.count + pip(card)
        sequence = List.append(model.sequence, { seat: seat, card: card })
        played = log(
            {
                ..model,
                hands: put_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
                count: count,
                sequence: sequence,
                pegged: List.append(model.pegged, { seat: seat, card: card }),
                last_player: seat,
            },
            "${seat_name(seat)} plays ${card_name(card)} for ${U64.to_str(count)}",
        )
        got = peg_points(List.map(sequence, |p| p.card), count)
        scored = award(played, seat, got.points, got.why)
        if scored.phase == "over" {
            scored
        } else {
            moved = advance(scored, seat)
            note = if got.points > 0 { " ${got.why} +${U64.to_str(got.points)}" } else { "" }
            if moved.phase == "over" or moved.hand_no != model.hand_no {
                { ..moved, last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)} count ${U64.to_str(count)}${note}. ${moved.last_msg}" }
            } else {
                { ..moved, last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)} count ${U64.to_str(count)}${note} NEXT ${seat_name(moved.turn)}" }
            }
        }
    }
}

## Who plays next after `seat` played: the other seat if it can, else the
## same seat (the other said go); when neither can, the last to play scores
## one for the go or the last card, and the count starts again with the
## seat after it. When both hands are empty the hand goes to the show.
advance : Model, U64 -> Model
advance = |model, seat| {
    other = 1 - seat
    if model.count == 31 {
        restart(model, other, seat)
    } else if can_play(model, other) {
        { ..model, turn: other }
    } else if can_play(model, seat) {
        log({ ..model, turn: seat }, "${seat_name(other)} says go")
    } else {
        empty = List.is_empty(hand_of(model, 0)) and List.is_empty(hand_of(model, 1))
        scored = award(model, seat, 1, if empty { "last card" } else { "go" })
        if scored.phase == "over" { scored } else { restart(scored, other, seat) }
    }
}

## Start the count again, led by `leader` if it still holds a card.
restart : Model, U64, U64 -> Model
restart = |model, leader, fallback| {
    fresh = { ..model, count: 0, sequence: [] }
    if !(List.is_empty(hand_of(fresh, leader))) {
        { ..fresh, turn: leader }
    } else if !(List.is_empty(hand_of(fresh, fallback))) {
        { ..fresh, turn: fallback }
    } else {
        show(fresh)
    }
}

## Count the non-dealer's hand, the dealer's hand and the crib, then deal
## the next hand unless someone has reached 121.
show : Model -> Model
show = |model| {
    up = starter(model)
    dealer = dealer_of(model.hand_no)
    pone = pone_of(model.hand_no)
    counts = [
        { seat: pone, cards: list_at(model.kept, pone), crib: Bool.False, label: "hand" },
        { seat: dealer, cards: list_at(model.kept, dealer), crib: Bool.False, label: "hand" },
        { seat: dealer, cards: model.crib, crib: Bool.True, label: "crib" },
    ]
    counted = List.fold(counts, model, |acc, c| {
        if acc.phase == "over" {
            acc
        } else {
            got = score_hand(c.cards, up, c.crib)
            shown = log(acc, "show ${seat_name(c.seat)} ${c.label} ${deck_text(c.cards)} with ${card_name(up)}: ${got.note} = ${U64.to_str(got.points)}")
            award(shown, c.seat, got.points, c.label)
        }
    })
    if counted.phase == "over" {
        counted
    } else {
        revealed = reveal(counted)
        next = deal(revealed)
        { ..next, last_msg: "SHOW hand ${U64.to_str(model.hand_no)} ${scores_text(counted.scores)}. ${next.last_msg}" }
    }
}

# --- Projection ----------------------------------------------------------------

plays_line : List(Play) -> Str
plays_line = |plays| if List.is_empty(plays) { "(none)" } else { Str.join_with(List.map(plays, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }

## The lines one viewer may see: only that seat's hand, never the crib
## before the show.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    up = starter(model)
    up_text = if up < 52 { card_name(up) } else { "not cut yet" }
    counts = "cards held: p1=${U64.to_str(List.len(hand_of(model, 0)))} p2=${U64.to_str(List.len(hand_of(model, 1)))} crib=${U64.to_str(List.len(model.crib))}"
    public = [
        "scores: ${scores_text(model.scores)} (game ${U64.to_str(game_target)})",
        "dealer: ${seat_name(dealer_of(model.hand_no))} (the crib is theirs)",
        "starter: ${up_text}",
        "count: ${U64.to_str(model.count)}, since the count began: ${plays_line(model.sequence)}",
        "played this hand: ${plays_line(model.pegged)}",
        counts,
    ]
    if idx >= max_seats {
        public
    } else {
        hand = hand_of(model, idx)
        prompt = if model.phase == "discard" and List.is_empty(list_at(model.kept, idx)) {
            ["lay away two cards: discard <card> <card>"]
        } else if model.phase == "peg" and model.turn == idx {
            ["your turn, legal: ${deck_text(legal_cards(model, idx))}"]
        } else {
            []
        }
        hand_text = if List.is_empty(hand) { "(empty)" } else { deck_text(hand) }
        List.concat(List.concat(["your hand: ${hand_text}"], prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = match model.phase {
        "discard" => "laying away"
        "peg" => "turn=${seat_name(model.turn)} count=${U64.to_str(model.count)}"
        _ => "winner=${seat_name(model.winner)}"
    }
    "CRIBBAGE viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} dealer=${seat_name(dealer_of(model.hand_no))} phase=${model.phase} ${state} ${scores_text(model.scores)}"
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
        Ui.page("Cribbage", [
            Ui.heading(1, "Cribbage as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("cribbage", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Cribbage", root, [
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

## Records carry only public facts: counts, the starter once cut, the
## pegging, scores, the commitment and the journal, whose hands and crib
## appear only in the show and the reveal.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("cribbage") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.hand_no))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "starter", value: RocJson.String(if starter(model) < 52 { card_name(starter(model)) } else { "" }) },
    { key: "count", value: num(model.count) },
    { key: "sequence", value: RocJson.String(plays_line(model.sequence)) },
    { key: "pegged", value: RocJson.String(plays_line(model.pegged)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(2), |s| num(List.len(hand_of(model, s))))) },
    { key: "crib_size", value: num(List.len(model.crib)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cribbage") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seat_names, |s| RocJson.String(s))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { seat_name(model.winner) } else { "in_progress" }) },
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
    { key: "v", value: RocJson.String("CRIBBAGE1") },
    { key: "seed", value: num(model.seed) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "kept", value: cards_json(model.kept) },
    { key: "hands", value: cards_json(model.hands) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: num(model.turn) },
    { key: "sequence", value: RocJson.String(plays_text(model.sequence)) },
    { key: "pegged", value: RocJson.String(plays_text(model.pegged)) },
    { key: "last_player", value: num(model.last_player) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "winner", value: num(model.winner) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

same_cards : List(U64), List(U64) -> Bool
same_cards = |a, b| sort_cards(a) == sort_cards(b) and distinct(a) == List.len(a) and distinct(b) == List.len(b)

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment, the starter and the six cards each seat was dealt are
## always the dealer's own. The crib and the count are derived again from
## the kept hands and the play, and the snapshot is refused unless every
## card a seat holds, kept or played came from its own deal.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "CRIBBAGE1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            hand_no = json_u64_or(obj, "hand_no", 0)
            phase = json_str_or(obj, "phase", "")
            viewer = json_str_or(obj, "viewer", "p1")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or !List.any(["discard", "peg", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, "p1"), hand_no: hand_no - 1 })
                kept = List.map(json_array(obj, "kept"), |v| parse_cards(json_as_str(v)))
                hands = List.map(json_array(obj, "hands"), |v| parse_cards(json_as_str(v)))
                sequence = parse_plays(json_str_or(obj, "sequence", ""))
                pegged = parse_plays(json_str_or(obj, "pegged", ""))
                scores = List.map(json_array(obj, "scores"), |v| json_num(v))
                winner = json_u64_or(obj, "winner", max_seats)
                turn = json_u64_or(obj, "turn", 0)
                deal_of = |s| list_at(dealt.dealt, s)
                played_by = |s| List.map(List.keep_if(pegged, |p| p.seat == s), |p| p.card)
                laid = |s| !(List.is_empty(list_at(kept, s)))
                shape_ok = List.len(kept) == 2 and List.len(hands) == 2 and List.len(scores) == 2 and turn < 2
                seat_ok = |s| {
                    if laid(s) {
                        List.len(list_at(kept, s)) == 4 and List.all(list_at(kept, s), |c| holds(deal_of(s), c)) and same_cards(List.concat(list_at(hands, s), played_by(s)), list_at(kept, s))
                    } else {
                        phase == "discard" and same_cards(list_at(hands, s), deal_of(s)) and List.is_empty(played_by(s))
                    }
                }
                crib = sort_cards(List.fold(List.keep_if(seq(2), laid), [], |acc, s| List.concat(acc, List.keep_if(deal_of(s), |c| !(holds(list_at(kept, s), c))))))
                count = List.fold(sequence, 0, |acc, p| acc + pip(p.card))
                tail_ok = List.len(sequence) <= List.len(pegged) and List.take_last(pegged, List.len(sequence)) == sequence and count <= 31
                over_ok = if phase == "over" { winner < 2 and at(scores, winner) >= game_target } else { winner == max_seats and List.all(scores, |s| s < game_target) }
                peg_ok = phase == "discard" or (laid(0) and laid(1))
                turn_ok = phase != "peg" or List.any(list_at(hands, turn), |c| count + pip(c) <= 31)
                if !turn_ok or !shape_ok or !(seat_ok(0)) or !(seat_ok(1)) or !tail_ok or !over_ok or !peg_ok {
                    init(0)
                } else {
                    {
                        ..dealt,
                        kept: kept,
                        hands: List.map(hands, sort_cards),
                        crib: crib,
                        phase: phase,
                        turn: turn,
                        count: count,
                        sequence: sequence,
                        pegged: pegged,
                        last_player: json_u64_or(obj, "last_player", 0) % 2,
                        scores: scores,
                        winner: winner,
                        viewer: if seat_index(viewer) < max_seats or viewer == "spectator" { viewer } else { "p1" },
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY cribbage")),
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

## Each seat lays away the first two cards of its hand.
lay_away : Model -> Model
lay_away = |model| List.fold(seq(2), model, |acc, s| {
    h = hand_of(acc, s)
    run(acc, ["as ${seat_name(s)}", "discard ${card_name(at(h, 0))} ${card_name(at(h, 1))}"])
})

## The seat on turn plays its first legal card, up to `count` times, within
## the current hand.
autopeg : Model, U64 -> Model
autopeg = |model, count| List.fold(seq(count), model, |m, _| {
    if m.phase == "peg" and m.hand_no == model.hand_no {
        card = List.first(legal_cards(m, m.turn)) ?? 52
        run(m, ["as ${seat_name(m.turn)}", "play ${card_name(card)}"])
    } else {
        m
    }
})

cards : Str -> List(U64)
cards = |text| parse_cards(text)

score_of : Str, Str, Bool -> U64
score_of = |hand, up, is_crib| score_hand(cards(hand), parse_card(up), is_crib).points

peg_of : Str -> { points : U64, why : Str }
peg_of = |text| {
    played = cards(text)
    peg_points(played, List.fold(played, 0, |acc, c| acc + pip(c)))
}

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

# Cards: names round-trip; the ace is low and court cards count ten.
expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
expect crib_rank(parse_card("AC")) == 1 and pip(parse_card("AC")) == 1 and pip(parse_card("KD")) == 10 and crib_rank(parse_card("JH")) == 11 and pip(parse_card("5S")) == 5

# The show: the 29 hand, a nothing hand, flushes in a hand and a crib, a
# double run of four, and nobs.
expect score_hand(cards("5C 5D 5S JH"), parse_card("5H"), Bool.False) == { points: 29, note: "fifteens 16, pairs 12, nobs 1" }
expect score_hand(cards("2C 4D 6S 8H"), parse_card("KC"), Bool.False) == { points: 0, note: "nineteen" }
expect score_of("2H 4H 6H 8H", "KC", Bool.False) == 4 and score_of("2H 4H 6H 8H", "KC", Bool.True) == 0
expect score_of("2H 4H 6H 8H", "KH", Bool.False) == 5 and score_of("2H 4H 6H 8H", "KH", Bool.True) == 5
expect score_hand(cards("3C 4D 5S 5H"), parse_card("6C"), Bool.False) == { points: 14, note: "fifteens 4, pairs 2, runs 8" }
expect score_hand(cards("JC 2D 4S 9H"), parse_card("KC"), Bool.False) == { points: 3, note: "fifteens 2, nobs 1" }
expect score_of("JC 2D 4S 9H", "KD", Bool.False) == 2

# Pegging: fifteen, a pair, a pair royal, a run with fifteen, thirty-one,
# and a run broken by the card before it.
expect peg_of("5C KD") == { points: 2, why: "fifteen" }
expect peg_of("7C 7D") == { points: 2, why: "pair" }
expect peg_of("7C 7D 7S") == { points: 6, why: "pair royal" }
expect peg_of("4C 6D 5S") == { points: 5, why: "fifteen, run of 3" }
expect peg_of("KC QD 5S 6H") == { points: 2, why: "thirty-one" }
expect peg_of("3C 4D 6S 5H 2C") == { points: 5, why: "run of 5" }
expect peg_of("5C 3D 4S 6H").points == 4 and peg_of("9C 3D 4S 6H").points == 0

# The first deal: six cards each, all distinct, the crib empty, no starter
# yet, the commitment matches, and the same seed deals the same cards.
expect {
    m = init(42)
    all = List.concat(hand_of(m, 0), hand_of(m, 1))
    List.all(m.hands, |h| List.len(h) == 6)
    and distinct(all) == 12
    and List.all(all, |c| List.any(List.take_first(m.deck, 12), |d| d == c))
    and m.crib == []
    and starter(m) == 52
    and m.commit == commitment(1, m.deck)
    and snapshot(init(42)) == snapshot(m)
    and m.phase == "discard"
    and m.last_msg == "DEAL hand 1 dealer p1 DISCARD two each to p1's crib"
}

# Projections: a seat sees its own hand only; a spectator sees none;
# records carry no card of either hand or the crib.
expect {
    m = init(42)
    p1 = Str.join_with(projection(m, "p1"), "\n")
    p2 = Str.join_with(projection(m, "p2"), "\n")
    spec = Str.join_with(projection(m, "spectator"), "\n")
    quiet = records({ ..m, journal: [], last_msg: "" })
    Str.contains(p1, "your hand: ${deck_text(hand_of(m, 0))}")
    and List.all(hand_of(m, 1), |c| !(Str.contains(p1, card_name(c))))
    and List.all(hand_of(m, 0), |c| !(Str.contains(p2, card_name(c))))
    and !(Str.contains(spec, "your hand"))
    and List.all(List.take_first(m.deck, 13), |c| !(Str.contains(quiet, card_name(c))))
}

# Laying away: the discard is checked, then both cribs cards in, the
# starter cut and the non-dealer leads.
expect {
    m = init(42)
    h = hand_of(m, 0)
    a = card_name(at(h, 0))
    b = card_name(at(h, 1))
    theirs = card_name(at(hand_of(m, 1), 0))
    one = run(m, ["as p1", "discard ${a} ${b}"])
    both = lay_away(m)
    run(m, ["as spectator", "discard ${a} ${b}"]).last_msg == "ERROR: spectator_cannot_act"
    and run(m, ["as p1", "discard ${a} ${a}"]).last_msg == "ERROR: name_two_different_cards"
    and run(m, ["as p1", "discard ${a} ${theirs}"]).last_msg == "ERROR: not_in_hand"
    and run(m, ["as p1", "play ${a}"]).last_msg == "ERROR: not_pegging"
    and one.last_msg == "DISCARD p1 WAIT p2"
    and run(one, ["discard ${card_name(at(hand_of(one, 0), 0))} ${card_name(at(hand_of(one, 0), 1))}"]).last_msg == "ERROR: already_discarded"
    and List.len(hand_of(one, 0)) == 4
    and both.phase == "peg"
    and List.len(both.crib) == 4
    and List.all(both.hands, |x| List.len(x) == 4)
    and starter(both) == (List.get(both.deck, 12) ?? 52)
    and both.turn == 1
    and Str.starts_with(both.last_msg, "CUT ${card_name(starter(both))}")
    and run(both, ["as p1", "play ${card_name(at(hand_of(both, 0), 0))}"]).last_msg == "ERROR: not_your_turn p2"
}

# A jack cut as the starter gives the dealer two for his heels.
expect {
    seed = List.fold(seq(400), 0, |found, i| if found == 0 and crib_rank(List.get(shuffled(i + 2, 1), 12) ?? 0) == 11 { i + 2 } else { found })
    m = lay_away(init(seed))
    seed > 0 and at(m.scores, 0) == 2 and at(m.scores, 1) == 0 and Str.contains(m.last_msg, "his heels p1 +2")
}

# Pegging over 31 is refused; when neither seat can play the last to play
# scores one for the go and the other seat leads the next count.
expect {
    base = lay_away(init(42))
    over = { ..base, hands: [cards("KC"), cards("KD 9S")], count: 25, sequence: [], turn: 1 }
    go = { ..base, hands: [cards("KC"), cards("5D 9S")], count: 20, sequence: [], turn: 1, scores: [0, 0] }
    after = run(go, ["as p2", "play 9S"])
    run(over, ["as p2", "play KD"]).last_msg == "ERROR: count_over_31"
    and after.scores == [0, 1]
    and after.count == 0
    and after.turn == 0
    and after.sequence == []
}

# Thirty-one scores two and starts the count again with the other seat.
expect {
    base = lay_away(init(42))
    hit = { ..base, hands: [cards("KC 2H"), cards("AC 3D")], count: 30, sequence: [], turn: 1, scores: [0, 0] }
    after = run(hit, ["as p2", "play AC"])
    after.scores == [0, 2] and after.count == 0 and after.turn == 0
}

# Reaching 121 ends the game at once; a loser below 91 is skunked.
expect {
    base = lay_away(init(42))
    near = { ..base, hands: [cards("2H"), cards("KD 3S")], count: 5, sequence: [{ seat: 0, card: parse_card("5C") }], turn: 1, scores: [80, 119] }
    close = { ..near, scores: [95, 119] }
    won = run(near, ["as p2", "play KD"])
    won.phase == "over"
    and won.winner == 1
    and won.last_msg == "OVER p2 won p1=80 p2=121 skunk"
    and run(close, ["as p2", "play KD"]).last_msg == "OVER p2 won p1=95 p2=121"
    and run(won, ["as p1", "play 2H"]).last_msg == "ERROR: not_pegging"
}

# A whole hand: the count never passes 31, all eight cards are pegged, the
# show counts both hands and the crib, and the deal passes to p2.
expect {
    m = lay_away(init(42))
    steps = List.fold(seq(8), [m], |acc, _| List.append(acc, autopeg(List.last(acc) ?? m, 1)))
    last = autopeg(m, 8)
    List.all(steps, |s| s.count <= 31)
    and last.hand_no == 2
    and last.phase == "discard"
    and dealer_of(last.hand_no) == 1
    and List.len(List.keep_if(last.journal, |l| Str.starts_with(l, "show "))) == 3
    and List.any(last.journal, |l| Str.contains(l, "reveal deck ") and Str.contains(l, "commitment ok"))
    and at(last.scores, 0) + at(last.scores, 1) > 0
}

# Snapshot and restore keep the game at every step and play on the same;
# a snapshot that moves a card to the other seat is refused.
expect {
    m = lay_away(init(42))
    states = List.fold(seq(6), [init(42), m], |acc, _| List.append(acc, autopeg(List.last(acc) ?? m, 1)))
    mid = autopeg(m, 3)
    back = restore(snapshot(mid))
    stolen = snapshot({ ..mid, hands: put_at(mid.hands, 0, List.append(hand_of(mid, 0), at(hand_of(mid, 1), 0))) })
    List.all(states, |s| snapshot(restore(snapshot(s))) == snapshot(s))
    and back.commit == mid.commit
    and snapshot(autopeg(back, 8)) == snapshot(autopeg(mid, 8))
    and snapshot(restore(stolen)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}

# Several hands in a row stay consistent and alternate the deal.
expect {
    two = autopeg(lay_away(autopeg(lay_away(init(9)), 8)), 8)
    two.hand_no == 3 or two.phase == "over"
}

# Commands: help, viewers and unknown words.
expect {
    m = init(42)
    Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS:")
    and run(m, ["as p3"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["go"]).last_msg == "ERROR: go_is_automatic"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and Str.starts_with(run(m, ["new 5"]).last_msg, "NEW match DEAL hand 1")
    and run(m, ["fly"]).last_msg == "ERROR: unknown_command fly"
}
