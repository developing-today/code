import lib.Ui
import lib.Line
import lib.RocJson

## gin-rummy: two-player Gin Rummy to 100 with per-viewer hands.
##
## Hidden-information game suite (#26244). Pure and deterministic: each
## hand's deck is shuffled from the match seed and the hand number, never
## from a clock, so the same commands give the same game on every platform.
##
## - Each player gets ten cards and the next card starts the discard pile.
##   The non-dealer may take that upcard or pass; then the dealer may; if
##   both pass, the non-dealer draws from the stock.
## - A turn is a draw, from the stock or the top of the discard pile, then a
##   discard. The card just taken from the discard pile cannot be thrown
##   back the same turn.
## - Melds are sets of three or four of a rank and runs of three or more in
##   one suit, ace low. Cards in no meld are deadwood: aces 1, number cards
##   their value, faces 10. The best arrangement is always found for you.
## - Discarding with `knock` ends the hand when the knocker's deadwood is 10
##   or less. The defender lays off cards on the knocker's melds, unless
##   the knocker has gin (no deadwood), which scores 25 plus the defender's
##   deadwood. Otherwise the knocker scores the difference, or the defender
##   undercuts with equal or less deadwood and scores 25 plus the difference.
## - The winner of a hand deals the next. When two cards are left in the
##   stock after a discard, the hand is a wash and is dealt again.
## - The first to the target wins the match, with 100 for the game and 25
##   for every hand won added to the final totals.
## - Every view is a projection for one viewer, picked with `as`. A player
##   sees only their own hand; a spectator sees none. The discard pile is
##   public. Records carry no card in a hand; both hands are revealed in the
##   journal when a hand ends.

Model : {
    seed : U64,
    target : U64,
    hand_no : U64,
    dealer : U64,
    deck : List(U64),
    used : U64,
    hands : List(List(U64)),
    discard : List(U64),
    phase : Str,
    passes : U64,
    turn : U64,
    taken : U64,
    scores : List(U64),
    boxes : List(U64),
    winner : U64,
    viewer : Str,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
}

Arrangement : { dead : U64, melds : List(List(U64)), loose : List(U64) }

Layoff : { melds : List(List(U64)), left : List(U64), laid : List(U64) }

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

default_target : U64
default_target = 100

no_card : U64
no_card = 52

max_journal : U64
max_journal = 200

## Twenty cards are dealt and one starts the discard pile.
dealt_count : U64
dealt_count = 21

## The hand is a wash once a discard leaves this many cards in the stock.
wash_at : U64
wash_at = 2

init : U64 -> Model
init = |seed| new_match(norm_seed(seed), default_target, "p1")

## Seeds live in 1 to 1000000006, so every accepted seed survives a save.
norm_seed : U64 -> U64
norm_seed = |seed| {
    r = seed % 1000000007
    if r == 0 { 1 } else { r }
}

new_match : U64, U64, Str -> Model
new_match = |seed, target, viewer| deal({
    seed: seed,
    target: target,
    hand_no: 0,
    dealer: 1,
    deck: [],
    used: 0,
    hands: [[], []],
    discard: [],
    phase: "upcard",
    passes: 0,
    turn: 0,
    taken: no_card,
    scores: [0, 0],
    boxes: [0, 0],
    winner: 99,
    viewer: viewer,
    journal: [],
    steps: 0,
    last_msg: "READY gin-rummy",
})

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -------------------------------------------------------------------

shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 29) }
    mixed = List.fold(seq(52), start, |acc, _| {
        roll = xorshift(acc.rng)
        n = List.len(acc.left)
        pick = (roll / 1024) % n
        card = List.get(acc.left, pick) ?? 0
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, card), rng: roll }
    })
    mixed.out
}

## Deal the next hand: ten cards to each player, the non-dealer's first,
## then the upcard.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    first = 1 - model.dealer
    mine = sort_cards(List.take_first(deck, 10))
    theirs = sort_cards(List.sublist(deck, { start: 10, len: 10 }))
    upcard = at(deck, 20)
    hands = put_at(put_at([[], []], first, mine), model.dealer, theirs)
    dealt = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        used: 0,
        hands: hands,
        discard: [upcard],
        phase: "upcard",
        passes: 0,
        turn: first,
        taken: no_card,
    }
    logged = log(dealt, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(model.dealer)}, upcard ${card_name(upcard)}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} upcard ${card_name(upcard)}, ${seat_name(first)} to take or pass" }
}

stock_left : Model -> U64
stock_left = |model| 52 - dealt_count - model.used

top_discard : Model -> U64
top_discard = |model| List.last(model.discard) ?? no_card

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    card = parse_card(arg(cmd.args, 0))
    result = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "take" => act(model, "take", no_card)
        "pass" => act(model, "pass", no_card)
        "draw" => act(model, "draw", no_card)
        "discard" => act(model, "discard", card)
        "knock" => act(model, "knock", card)
        "gin" => act(model, "gin", card)
        "new" => handle_new(model, cmd.args)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE gin-rummy" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|p2|spectator | take | pass | draw | discard <card> | knock <card> | gin <card> | new <seed> [target 10-1000] | quit. Cards are rank then suit: AC, 7D, 10H or TH, KS."

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < 2 or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = parse_u64_or(arg(args, 0), 0)
    target = if List.len(args) >= 2 { parse_u64_or(arg(args, 1), 0) } else { default_target }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if target < 10 or target > 1000 {
        { ..model, last_msg: "ERROR: invalid_target 10 to 1000" }
    } else {
        fresh = new_match(norm_seed(seed), target, model.viewer)
        { ..fresh, last_msg: "NEW match to ${U64.to_str(target)} ${fresh.last_msg}" }
    }
}

act : Model, Str, U64 -> Model
act = |model, action, card| {
    seat = seat_index(model.viewer)
    if seat >= 2 {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else {
        problem = refusal(model, seat, action, card)
        if problem != "" {
            { ..model, last_msg: "ERROR: ${problem}" }
        } else {
            apply(model, seat, action, card)
        }
    }
}

## Why `seat` may not take `action` with `card` now, or `""`.
refusal : Model, U64, Str, U64 -> Str
refusal = |model, seat, action, card| {
    hand = list_at(model.hands, seat)
    throws = action == "discard" or action == "knock" or action == "gin"
    if model.phase == "upcard" {
        if action == "take" or action == "pass" { "" } else { "take_or_pass_the_upcard ${card_name(top_discard(model))}" }
    } else if model.phase == "draw" {
        if action == "draw" {
            ""
        } else if action == "take" and model.passes == 2 {
            "must_draw_from_stock"
        } else if action == "take" and List.is_empty(model.discard) {
            "discard_pile_empty"
        } else if action == "take" {
            ""
        } else if action == "pass" {
            "nothing_to_pass"
        } else {
            "draw_first"
        }
    } else if !throws {
        if action == "pass" { "nothing_to_pass" } else { "already_drew discard next" }
    } else if card == no_card {
        "unknown_card"
    } else if !holds(hand, card) {
        "not_in_hand ${card_name(card)}"
    } else if card == model.taken {
        "cannot_discard_the_card_just_taken ${card_name(card)}"
    } else {
        left = best(without(hand, card)).dead
        if action == "knock" and left > 10 {
            "cannot_knock deadwood ${U64.to_str(left)}"
        } else if action == "gin" and left > 0 {
            "not_gin deadwood ${U64.to_str(left)}"
        } else {
            ""
        }
    }
}

## Carry out a checked action.
apply : Model, U64, Str, U64 -> Model
apply = |model, seat, action, card| {
    who = seat_name(seat)
    hand = list_at(model.hands, seat)
    if action == "take" {
        top = top_discard(model)
        took = {
            ..model,
            hands: put_at(model.hands, seat, sort_cards(List.append(hand, top))),
            discard: List.take_first(model.discard, List.len(model.discard) - 1),
            phase: "discard",
            taken: top,
        }
        logged = log(took, "${who} takes ${card_name(top)} from the discard pile")
        { ..logged, last_msg: "TAKE ${who} ${card_name(top)}" }
    } else if action == "pass" {
        passes = model.passes + 1
        if passes == 1 {
            logged = log({ ..model, passes: passes, turn: model.dealer }, "${who} passes the upcard")
            { ..logged, last_msg: "PASS ${who}, ${seat_name(model.dealer)} to take or pass" }
        } else {
            first = 1 - model.dealer
            logged = log({ ..model, passes: passes, turn: first, phase: "draw" }, "${who} passes the upcard")
            { ..logged, last_msg: "PASS ${who}, ${seat_name(first)} draws from the stock" }
        }
    } else if action == "draw" {
        card_drawn = at(model.deck, dealt_count + model.used)
        drew = {
            ..model,
            used: model.used + 1,
            hands: put_at(model.hands, seat, sort_cards(List.append(hand, card_drawn))),
            phase: "discard",
            passes: 3,
            taken: no_card,
        }
        logged = log(drew, "${who} draws from the stock")
        { ..logged, last_msg: "DRAW ${who}, ${U64.to_str(stock_left(drew))} left in the stock" }
    } else {
        thrown = {
            ..model,
            hands: put_at(model.hands, seat, without(hand, card)),
            discard: List.append(model.discard, card),
            passes: 3,
            taken: no_card,
        }
        verb = if action == "discard" { "discards" } else { "knocks with" }
        logged = log(thrown, "${who} ${verb} ${card_name(card)}")
        if action != "discard" {
            end_hand(logged, seat)
        } else if stock_left(logged) <= wash_at {
            washed = log(logged, "hand ${U64.to_str(model.hand_no)} is a wash: ${U64.to_str(wash_at)} cards left in the stock")
            redealt = deal(washed)
            { ..redealt, last_msg: "WASH hand ${U64.to_str(model.hand_no)}, ${redealt.last_msg}" }
        } else {
            other = 1 - seat
            { ..logged, phase: "draw", turn: other, last_msg: "DISCARD ${who} ${card_name(card)}, ${seat_name(other)} to draw" }
        }
    }
}

# --- Ending a hand --------------------------------------------------------------

## Score a knock or gin by `knocker`, reveal both hands, and deal the next
## hand or end the match.
end_hand : Model, U64 -> Model
end_hand = |model, knocker| {
    defender = 1 - knocker
    kh = list_at(model.hands, knocker)
    dh = list_at(model.hands, defender)
    k = best(kh)
    shown = log(model, "${seat_name(knocker)} shows ${melds_text(k.melds)}${loose_text(k.loose)}")
    if k.dead == 0 {
        d = best(dh)
        points = 25 + d.dead
        revealed = log(shown, "${seat_name(defender)} shows ${melds_text(d.melds)}${loose_text(d.loose)}, no layoff against gin")
        score_hand(revealed, knocker, points, "GIN ${seat_name(knocker)} scores ${U64.to_str(points)}")
    } else {
        d = defend(k.melds, dh)
        laid = if List.is_empty(d.laid) { "" } else { ", lays off ${deck_text(d.laid)}" }
        revealed = log(shown, "${seat_name(defender)} shows ${melds_text(d.melds)}${loose_text(d.left)}${laid}")
        left = points_of(d.left)
        if left <= k.dead {
            points = 25 + k.dead - left
            score_hand(revealed, defender, points, "UNDERCUT ${seat_name(defender)} scores ${U64.to_str(points)}, deadwood ${U64.to_str(left)} against ${U64.to_str(k.dead)}")
        } else {
            points = left - k.dead
            score_hand(revealed, knocker, points, "KNOCK ${seat_name(knocker)} scores ${U64.to_str(points)}, deadwood ${U64.to_str(k.dead)} against ${U64.to_str(left)}")
        }
    }
}

score_hand : Model, U64, U64, Str -> Model
score_hand = |model, winner, points, note| {
    scores = put_at(model.scores, winner, at(model.scores, winner) + points)
    boxes = put_at(model.boxes, winner, at(model.boxes, winner) + 1)
    scored = log({ ..model, scores: scores, boxes: boxes }, "${note}; scores p1 ${U64.to_str(at(scores, 0))}, p2 ${U64.to_str(at(scores, 1))}")
    if at(scores, winner) >= model.target {
        totals = List.map(seq(2), |s| at(scores, s) + 25 * at(boxes, s) + (if s == winner { 100 } else { 0 }))
        summary = "${seat_name(winner)} wins the match, totals p1 ${U64.to_str(at(totals, 0))}, p2 ${U64.to_str(at(totals, 1))} with 100 for the game and 25 per hand won"
        ended = log(scored, summary)
        { ..ended, phase: "over", winner: winner, last_msg: "${note}. GAME ${summary}" }
    } else {
        redealt = deal({ ..scored, dealer: winner })
        { ..redealt, last_msg: "${note}. ${redealt.last_msg}" }
    }
}

## The defender's best result: the arrangement of melds that leaves the
## least deadwood once every card that fits the knocker's melds is laid off.
defend : List(List(U64)), List(U64) -> { melds : List(List(U64)), left : List(U64), laid : List(U64) }
defend = |kmelds, hand| {
    fitting = List.keep_if(hand, |c| List.any(kmelds, |m| fits(m, c)))
    plain = best(hand)
    eager = best_with(hand, fitting)
    a = lay(kmelds, plain.loose, [])
    b = lay(kmelds, eager.loose, [])
    if points_of(b.left) < points_of(a.left) {
        { melds: eager.melds, left: b.left, laid: b.laid }
    } else {
        { melds: plain.melds, left: a.left, laid: a.laid }
    }
}

# --- Melds ---------------------------------------------------------------------

## Deadwood points: ace 1, number cards their value, faces 10.
value : U64 -> U64
value = |card| {
    r = rank(card) + 1
    if r > 10 { 10 } else { r }
}

points_of : List(U64) -> U64
points_of = |cards| List.fold(cards, 0, |acc, c| acc + value(c))

best : List(U64) -> Arrangement
best = |cards| best_with(cards, [])

## The arrangement with the least deadwood, where the cards in `free` count
## nothing as deadwood. The lowest card is either deadwood or in one meld
## with it, so the search tries each.
best_with : List(U64), List(U64) -> Arrangement
best_with = |cards, free| {
    sorted = sort_cards(cards)
    when_first(sorted, free)
}

when_first : List(U64), List(U64) -> Arrangement
when_first = |sorted, free| match List.first(sorted) {
    Err(_) => { dead: 0, melds: [], loose: [] }
    Ok(c) => {
        skip = when_first(List.drop_first(sorted, 1), free)
        cost = if holds(free, c) { 0 } else { value(c) }
        base = { dead: skip.dead + cost, melds: skip.melds, loose: List.prepend(skip.loose, c) }
        options = List.keep_if(candidates(sorted), |m| holds(m, c))
        List.fold(options, base, |acc, m| {
            sub = when_first(List.keep_if(sorted, |x| !holds(m, x)), free)
            if sub.dead < acc.dead { { dead: sub.dead, melds: List.prepend(sub.melds, m), loose: sub.loose } } else { acc }
        })
    }
}

## Every set and run that can be made from `cards`, which are sorted.
candidates : List(U64) -> List(List(U64))
candidates = |cards| {
    groups = List.fold(seq(13), [], |acc, r| {
        same = List.keep_if(cards, |c| rank(c) == r)
        n = List.len(same)
        if n == 4 {
            List.append(List.concat(acc, List.map(seq(4), |i| drop_index(same, i))), same)
        } else if n == 3 {
            List.append(acc, same)
        } else {
            acc
        }
    })
    runs = List.fold(seq(4), [], |acc, st| List.concat(acc, runs_in(List.keep_if(cards, |c| suit(c) == st))))
    List.concat(groups, runs)
}

## The runs of three or more in one suit's sorted cards.
runs_in : List(U64) -> List(List(U64))
runs_in = |suited| {
    n = List.len(suited)
    List.fold(seq(n), [], |acc, i| {
        List.fold(seq(n), acc, |inner, k| {
            len = k + 1
            if len < 3 or i + len > n {
                inner
            } else {
                part = List.sublist(suited, { start: i, len: len })
                low = rank(List.first(part) ?? 0)
                steady = List.all(seq(len), |j| rank(at(part, j)) == low + j)
                if steady { List.append(inner, part) } else { inner }
            }
        })
    })
}

drop_index : List(U64), U64 -> List(U64)
drop_index = |list, idx| List.concat(List.take_first(list, idx), List.drop_first(list, idx + 1))

## Whether `card` extends `meld`: a fourth card of a set's rank, or the card
## just below or above a run in its suit.
fits : List(U64), U64 -> Bool
fits = |meld, card| {
    head = List.first(meld) ?? 0
    grouped = List.all(meld, |m| rank(m) == rank(head))
    if grouped {
        rank(card) == rank(head) and !holds(meld, card)
    } else {
        low = List.fold(meld, 99, |acc, m| if rank(m) < acc { rank(m) } else { acc })
        high = List.fold(meld, 0, |acc, m| if rank(m) > acc { rank(m) } else { acc })
        suit(card) == suit(head) and (rank(card) + 1 == low or rank(card) == high + 1)
    }
}

## Lay off every loose card that fits one of `melds`, again and again, since
## a card laid on a run can make room for the next.
lay : List(List(U64)), List(U64), List(U64) -> Layoff
lay = |melds, loose, laid| {
    step = List.fold(loose, { melds: melds, left: [], laid: laid }, |acc, c| {
        idx = List.fold(seq(List.len(acc.melds)), 99, |found, i| if found == 99 and fits(list_at(acc.melds, i), c) { i } else { found })
        if idx == 99 {
            { ..acc, left: List.append(acc.left, c) }
        } else {
            { ..acc, melds: put_at(acc.melds, idx, sort_cards(List.append(list_at(acc.melds, idx), c))), laid: List.append(acc.laid, c) }
        }
    })
    if List.len(step.left) == List.len(loose) { step } else { lay(step.melds, step.left, step.laid) }
}

melds_text : List(List(U64)) -> Str
melds_text = |melds| if List.is_empty(melds) { "no melds" } else { Str.join_with(List.map(melds, |m| "[${deck_text(m)}]"), " ") }

loose_text : List(U64) -> Str
loose_text = |loose| if List.is_empty(loose) { ", no deadwood" } else { ", deadwood ${U64.to_str(points_of(loose))}: ${deck_text(loose)}" }

# --- Projection -----------------------------------------------------------------

## What `seat` may do on its turn.
options : Model -> Str
options = |model| {
    if model.phase == "upcard" {
        "take ${card_name(top_discard(model))} | pass"
    } else if model.phase == "draw" and (model.passes == 2 or List.is_empty(model.discard)) {
        "draw"
    } else if model.phase == "draw" {
        "draw | take ${card_name(top_discard(model))}"
    } else {
        "discard <card> | knock <card> | gin <card>"
    }
}

phase_word : Str -> Str
phase_word = |phase| if phase == "upcard" { "take or pass the upcard" } else if phase == "draw" { "draw" } else { "discard" }

## The lines one viewer may see: only that player's own hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    top = if List.is_empty(model.discard) { "empty" } else { "top ${card_name(top_discard(model))}" }
    head = [
        "hand ${U64.to_str(model.hand_no)} of a match to ${U64.to_str(model.target)}, dealt by ${seat_name(model.dealer)}",
        "scores: p1 ${U64.to_str(at(model.scores, 0))} (${U64.to_str(at(model.boxes, 0))} hands won), p2 ${U64.to_str(at(model.scores, 1))} (${U64.to_str(at(model.boxes, 1))} hands won)",
        "stock ${U64.to_str(stock_left(model))} cards; discard pile ${U64.to_str(List.len(model.discard))} cards, ${top}",
    ]
    own = if idx >= 2 or model.phase == "over" {
        []
    } else {
        hand = list_at(model.hands, idx)
        shape = if List.len(hand) == 10 {
            a = best(hand)
            "your melds: ${melds_text(a.melds)}${loose_text(a.loose)}"
        } else {
            "you hold 11 cards: discard one, or knock with one when 10 or less deadwood is left"
        }
        ["your hand: ${deck_text(hand)}", shape]
    }
    others = List.keep_if(seq(2), |s| s != idx)
    counts = List.map(others, |s| "${seat_name(s)} holds ${U64.to_str(List.len(list_at(model.hands, s)))} cards")
    turn = if model.phase == "over" {
        "match over: ${seat_name(model.winner)} wins"
    } else if idx == model.turn {
        "your turn: ${options(model)}"
    } else {
        "waiting for ${seat_name(model.turn)} to ${phase_word(model.phase)}"
    }
    List.append(List.concat(List.concat(head, own), counts), turn)
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "winner=${seat_name(model.winner)}" } else { "turn=${seat_name(model.turn)}" }
    "GIN viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} scores=${U64.to_str(at(model.scores, 0))}-${U64.to_str(at(model.scores, 1))} stock=${U64.to_str(stock_left(model))}"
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
        Ui.page("Gin Rummy", [
            Ui.heading(1, "Gin Rummy as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("gin-rummy", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Gin Rummy", root, [
        Ui.action("new", "new 1", "New match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

## Records carry only public facts: hand sizes, the discard pile, the stock
## count, the scores and the journal, whose reveal comes after a hand ends.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("gin-rummy") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "dealer", value: RocJson.String(seat_name(model.dealer)) },
    { key: "target", value: num(model.target) },
    { key: "stock", value: num(stock_left(model)) },
    { key: "discard", value: RocJson.String(deck_text(model.discard)) },
    { key: "hand_sizes", value: RocJson.Array(List.map(model.hands, |h| num(List.len(h)))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "hands_won", value: RocJson.Array(List.map(model.boxes, num)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("gin-rummy") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array([RocJson.String("p1"), RocJson.String("p2")]) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { seat_name(model.winner) } else { "in_progress" }) },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("GIN1") },
    { key: "seed", value: num(model.seed) },
    { key: "target", value: num(model.target) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "dealer", value: num(model.dealer) },
    { key: "used", value: num(model.used) },
    { key: "hands", value: RocJson.Array(List.map(model.hands, |h| RocJson.String(deck_text(h)))) },
    { key: "discard", value: RocJson.String(deck_text(model.discard)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "passes", value: num(model.passes) },
    { key: "turn", value: num(model.turn) },
    { key: "taken", value: num(model.taken) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "boxes", value: RocJson.Array(List.map(model.boxes, num)) },
    { key: "winner", value: num(model.winner) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## A restore rebuilds the deck from the seed and hand number and refuses a
## snapshot whose hands and discard pile are not exactly the cards dealt and
## drawn so far, each once.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "GIN1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            target = json_u64_or(obj, "target", 0)
            hand_no = json_u64_or(obj, "hand_no", 0)
            dealer = json_u64_or(obj, "dealer", 9)
            used = json_u64_or(obj, "used", 99)
            phase = json_str_or(obj, "phase", "")
            passes = json_u64_or(obj, "passes", 9)
            turn = json_u64_or(obj, "turn", 9)
            taken = json_u64_or(obj, "taken", 99)
            winner = json_u64_or(obj, "winner", 0)
            viewer = json_str_or(obj, "viewer", "p1")
            hands = List.map(json_array(obj, "hands"), |v| cards_in(json_as_str(v)))
            discard = cards_in(json_str_or(obj, "discard", ""))
            scores = List.map(json_array(obj, "scores"), json_num)
            boxes = List.map(json_array(obj, "boxes"), json_num)
            header_ok = seed > 0 and seed < 1000000007 and target >= 10 and target <= 1000 and hand_no >= 1 and hand_no <= 100000 and dealer < 2 and turn < 2 and passes <= 3 and used <= 52 - dealt_count - wash_at
            shape_ok = List.len(hands) == 2 and List.len(scores) == 2 and List.len(boxes) == 2 and List.all(scores, |s| s < 100000) and List.all(boxes, |b| b < 100000)
            if !header_ok or !shape_ok or !List.any(["upcard", "draw", "discard", "over"], |p| p == phase) {
                init(0)
            } else {
                deck = shuffled(seed, hand_no)
                dealt = List.take_first(deck, dealt_count + used)
                held = List.concat(List.concat(list_at(hands, 0), list_at(hands, 1)), discard)
                mover = List.len(list_at(hands, turn))
                waiter = List.len(list_at(hands, 1 - turn))
                cards_ok = List.len(held) == List.len(dealt) and distinct(held) == List.len(held) and List.all(held, |c| holds(dealt, c))
                sizes_ok = if phase == "discard" { mover == 11 and waiter == 10 } else if phase == "over" { mover + waiter >= 20 } else { mover == 10 and waiter == 10 }
                taken_ok = taken == no_card or (phase == "discard" and holds(list_at(hands, turn), taken))
                scores_ok = if phase == "over" { winner < 2 and at(scores, winner) >= target } else { List.all(scores, |s| s < target) }
                if !cards_ok or !sizes_ok or !taken_ok or !scores_ok {
                    init(0)
                } else {
                    {
                        seed: seed,
                        target: target,
                        hand_no: hand_no,
                        dealer: dealer,
                        deck: deck,
                        used: used,
                        hands: List.map(hands, sort_cards),
                        discard: discard,
                        phase: phase,
                        passes: passes,
                        turn: turn,
                        taken: taken,
                        scores: scores,
                        boxes: boxes,
                        winner: if phase == "over" { winner } else { 99 },
                        viewer: if seat_index(viewer) < 2 or viewer == "spectator" { viewer } else { "p1" },
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY gin-rummy")),
                    }
                }
            }
        }
}

# --- Cards ---------------------------------------------------------------------

## A card is `suit * 13 + rank`: suits clubs, diamonds, hearts and spades,
## and ranks ace (low) to king.
suit : U64 -> U64
suit = |card| card / 13

rank : U64 -> U64
rank = |card| card % 13

rank_chars : List(U8)
rank_chars = Str.to_utf8("A23456789TJQK")

suit_chars : List(U8)
suit_chars = Str.to_utf8("CDHS")

card_name : U64 -> Str
card_name = |card| if card >= 52 { "none" } else { bytes_to_str([List.get(rank_chars, rank(card)) ?? 63, List.get(suit_chars, suit(card)) ?? 63]) }

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

## `QS`, `10h`, `ah`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b })
    len = List.len(bytes)
    suit_byte = List.last(bytes) ?? 0
    rank_bytes = List.take_first(bytes, if len > 0 { len - 1 } else { 0 })
    st = index_of(suit_chars, suit_byte)
    rk = if rank_bytes == [49, 48] { 9 } else if List.len(rank_bytes) == 1 { index_of(rank_chars, List.first(rank_bytes) ?? 0) } else { 13 }
    if st < 4 and rk < 13 { st * 13 + rk } else { no_card }
}

## The cards named in `text`, skipping anything that is not a card.
cards_in : Str -> List(U64)
cards_in = |text| List.keep_if(List.map(List.keep_if(Str.split_on(text, " "), |w| w != ""), parse_card), |c| c < 52)

index_of : List(U8), U8 -> U64
index_of = |bytes, b| List.fold(seq(List.len(bytes)), List.len(bytes), |found, i| if found == List.len(bytes) and (List.get(bytes, i) ?? 0) == b { i } else { found })

sort_cards : List(U64) -> List(U64)
sort_cards = |cards| List.keep_if(seq(52), |c| holds(cards, c))

without : List(U64), U64 -> List(U64)
without = |cards, card| List.keep_if(cards, |c| c != card)

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if holds(acc, c) { acc } else { List.append(acc, c) }))

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(seq(List.len(seat_names)), 99, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.
put_at : List(a), U64, a -> List(a)
put_at = |list, idx, value| List.map_with_index(list, |x, i| if i == idx { value } else { x })

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, card| List.any(list, |x| x == card)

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

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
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

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## A table where p1 is to discard from `mine` and p2 holds `theirs`.
table : Str, Str -> Model
table = |mine, theirs| {
    start = init(7)
    { ..start, hands: [cards_in(mine), cards_in(theirs)], phase: "discard", turn: 0, taken: no_card, passes: 3 }
}

## A simple player: pass the upcard, draw from the stock, and throw the card
## that leaves the least deadwood, knocking when it can.
bot_step : Model -> Model
bot_step = |model| {
    seat = model.turn
    me = { ..model, viewer: seat_name(seat) }
    if model.phase == "upcard" {
        update(me, 1, "pass")
    } else if model.phase == "draw" {
        update(me, 1, "draw")
    } else {
        hand = list_at(model.hands, seat)
        pick = List.fold(List.keep_if(hand, |c| c != model.taken), { card: no_card, dead: 999 }, |acc, c| {
            d = best(without(hand, c)).dead
            if d < acc.dead { { card: c, dead: d } } else { acc }
        })
        word = if pick.dead <= 10 { "knock" } else { "discard" }
        update(me, 1, "${word} ${card_name(pick.card)}")
    }
}

autoplay : Model, U64 -> Model
autoplay = |model, n| if n == 0 or model.phase == "over" { model } else { autoplay(bot_step(model), n - 1) }

expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
expect parse_card("10h") == parse_card("TH") and parse_card("ac") == 0 and parse_card("1H") == no_card and parse_card("") == no_card

# Melds: sets and runs, ace low, and the arrangement with least deadwood.
expect best(cards_in("4H 5H 6H 7H 5S 5D 5C")).dead == 0
expect best(cards_in("AC 2C 3C")).dead == 0
expect best(cards_in("QC KC AC")).dead == 21
expect {
    a = best(cards_in("AC 2C 3C 7H 7S 7D KD 4S 9H 9C"))
    a.dead == 32 and List.len(a.melds) == 2
}

# Layoffs extend runs at either end and complete sets, card after card.
expect {
    laid = lay([cards_in("7H 8H 9H"), cards_in("5S 5D 5C")], cards_in("6H TH 5H 2C"), [])
    laid.left == cards_in("2C") and List.len(laid.laid) == 3
}

# The deal: ten cards each, one upcard, the non-dealer first, and records
# that carry no card from either hand.
expect {
    m = init(7)
    List.len(list_at(m.hands, 0)) == 10
    and List.len(list_at(m.hands, 1)) == 10
    and List.len(m.discard) == 1
    and stock_left(m) == 31
    and m.phase == "upcard"
    and m.turn == 0
    and m.dealer == 1
    and distinct(List.concat(List.concat(list_at(m.hands, 0), list_at(m.hands, 1)), m.discard)) == 21
    and !List.any(List.concat(list_at(m.hands, 0), list_at(m.hands, 1)), |c| Str.contains(records(m), card_name(c)))
}

# Each player sees only their own hand; a spectator sees none.
expect {
    m = init(7)
    theirs = list_at(m.hands, 1)
    mine = projection(m, "p1")
    List.any(mine, |l| l == "your hand: ${deck_text(list_at(m.hands, 0))}")
    and !List.any(mine, |l| List.any(theirs, |c| Str.contains(l, card_name(c))))
    and !List.any(projection(m, "spectator"), |l| Str.starts_with(l, "your hand"))
    and List.any(mine, |l| l == "p2 holds 10 cards")
}

# The upcard: the non-dealer, then the dealer, may take it; if both pass,
# the non-dealer must draw from the stock.
expect {
    m = init(7)
    up = card_name(top_discard(m))
    took = run(m, ["take"])
    both = run(m, ["pass", "as p2", "pass"])
    run(m, ["pass"]).turn == 1
    and took.phase == "discard"
    and List.len(list_at(took.hands, 0)) == 11
    and run(took, ["discard ${up}"]).last_msg == "ERROR: cannot_discard_the_card_just_taken ${up}"
    and both.phase == "draw" and both.turn == 0
    and run(both, ["as p1", "take"]).last_msg == "ERROR: must_draw_from_stock"
    and run(both, ["as p1", "draw"]).used == 1
}

# Commands out of turn or against the rules are refused with a reason.
expect {
    m = init(7)
    up = card_name(top_discard(m))
    took = run(m, ["take"])
    theirs = card_name(List.first(list_at(m.hands, 1)) ?? 0)
    run(m, ["draw"]).last_msg == "ERROR: take_or_pass_the_upcard ${up}"
    and run(m, ["as p2", "take"]).last_msg == "ERROR: not_your_turn p1"
    and run(m, ["as spectator", "pass"]).last_msg == "ERROR: spectator_cannot_act"
    and run(m, ["as p9"]).last_msg == "ERROR: invalid_viewer"
    and run(took, ["take"]).last_msg == "ERROR: already_drew discard next"
    and run(took, ["discard ${theirs}"]).last_msg == "ERROR: not_in_hand ${theirs}"
    and run(took, ["discard ZZ"]).last_msg == "ERROR: unknown_card"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["new 5 5"]).last_msg == "ERROR: invalid_target 10 to 1000"
    and run(m, ["shuffle"]).last_msg == "ERROR: unknown_command shuffle"
}

# A knock: the defender lays off on the knocker's melds, and the knocker
# scores the difference and deals the next hand.
expect {
    m = run(table("AC 2C 3C 7H 7S 7D 9S TS JS 2D KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H"), ["knock KH"])
    m.scores == [57, 0]
    and m.boxes == [1, 0]
    and m.hand_no == 2
    and m.dealer == 0
    and Str.starts_with(m.last_msg, "KNOCK p1 scores 57, deadwood 2 against 59")
    and List.any(m.journal, |l| Str.contains(l, "lays off 4C 5C"))
    and run(table("AC 2C 3C 7H 7S 7D 9S TS JS 2D KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H"), ["gin KH"]).last_msg == "ERROR: not_gin deadwood 2"
    and run(table("AC 2C 3C 7H 7S 7D 9S 2D 4H KH JD", "4C 5C 9D 9H QD QH 3S 4S 6D 8H"), ["knock KH"]).last_msg == "ERROR: cannot_knock deadwood 25"
}

# An undercut: the defender with no more deadwood scores 25 plus the
# difference.
expect {
    m = run(table("AC 2C 3C 7H 7S 7D 9S TS JS 9D KH", "4D 5D 6D 8C 8H 8S QC QD QS 5H"), ["knock KH"])
    m.scores == [0, 29] and m.dealer == 1 and Str.starts_with(m.last_msg, "UNDERCUT p2 scores 29")
}

# Gin: 25 plus all the defender's deadwood, with no layoff, and the match
# ends at the target with the game and hand bonuses.
expect {
    hands = table("AC 2C 3C 7H 7S 7D 9S TS JS QS KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H")
    gin = run(hands, ["gin KH"])
    ended = run({ ..hands, scores: [10, 0] }, ["knock KH"])
    gin.scores == [93, 0]
    and Str.starts_with(gin.last_msg, "GIN p1 scores 93")
    and ended.phase == "over"
    and ended.winner == 0
    and Str.contains(ended.last_msg, "GAME p1 wins the match, totals p1 228, p2 0")
    and run(ended, ["draw"]).last_msg == "ERROR: match_over"
}

# Two cards left in the stock after a discard make the hand a wash.
expect {
    m = run(init(7), ["pass", "as p2", "pass", "as p1", "draw"])
    low = { ..m, used: 29 }
    w = run(low, ["discard ${card_name(List.first(list_at(m.hands, 0)) ?? 0)}"])
    w.hand_no == 2 and w.dealer == 1 and w.scores == [0, 0] and Str.starts_with(w.last_msg, "WASH hand 1")
}

# Snapshots round-trip and refuse cards that were not dealt.
expect {
    m = init(7)
    took = run(m, ["take"])
    drew = run(m, ["pass", "as p2", "pass", "as p1", "draw"])
    knocked = run(table("AC 2C 3C 7H 7S 7D 9S TS JS 2D KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H"), ["knock KH"])
    stolen = { ..took, hands: put_at(took.hands, 1, put_at(list_at(took.hands, 1), 0, at(took.deck, 40))) }
    List.all([m, took, drew, knocked, run(m, ["as spectator"])], |s| restore(snapshot(s)) == s)
    and restore(snapshot(stolen)) == init(0)
    and restore("junk") == init(0)
}

# Two simple players finish a whole match, and its end survives a save.
expect {
    final = autoplay(run(init(3), ["new 11 30"]), 1500)
    final.phase == "over"
    and at(final.scores, final.winner) >= 30
    and restore(snapshot(final)) == final
}
