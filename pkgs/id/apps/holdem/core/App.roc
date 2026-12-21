import lib.Ui
import lib.Line
import lib.RocJson

## holdem: Texas Hold'em for 2 to 6 seats with play chips, per-viewer hole
## cards, side pots and a committed deck revealed after every hand.
##
## Hidden-information game suite (#21455). Pure and deterministic: the deck
## is shuffled from the match seed and the hand number, never from a clock,
## so the same commands give the same game on every platform. Chips are
## play chips only; nothing here stands for money.
##
## - Seats `p1` to `p6` (as many as the match has) start with the same
##   stack. The button moves clockwise each hand among seats with chips;
##   the next two seats post the small and big blinds, and heads-up the
##   button posts the small blind.
## - Each seat gets two hole cards, then the board deals three cards on the
##   flop, one on the turn and one on the river, with a betting round before
##   each and after the river. A seat may fold, check, call, bet, raise to a
##   total, or go all in. A raise must add at least the last raise; an
##   all-in for less is allowed and still has to be called.
## - The hand ends when one seat is left, or at the showdown, where each
##   remaining seat's best five of its seven cards is compared. All-ins make
##   side pots, each won by the best hand among the seats that paid into it;
##   a split gives the odd chip to the first winner left of the button.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hole cards; a spectator sees none. Hands shown at the
##   showdown are public. Records carry no hole card.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck and checks it against the commitment, so
##   folded hands are visible afterwards to anyone checking the deal.

Model : {
    seed : U64,
    players : U64,
    start_stack : U64,
    hand_no : U64,
    button : U64,
    deck : List(U64),
    commit : Str,
    stacks : List(U64),
    bets : List(U64),
    contrib : List(U64),
    in_hand : List(Bool),
    folded : List(Bool),
    allin : List(Bool),
    acted : List(Bool),
    phase : Str,
    turn : U64,
    current_bet : U64,
    min_raise : U64,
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
seat_names = ["p1", "p2", "p3", "p4", "p5", "p6"]

small_blind : U64
small_blind = 10

big_blind : U64
big_blind = 20

default_players : U64
default_players = 4

default_stack : U64
default_stack = 1000

max_journal : U64
max_journal = 200

streets : List(Str)
streets = ["preflop", "flop", "turn", "river"]

init : U64 -> Model
init = |seed| new_match(norm_seed(seed), default_players, default_stack, "p1")

## Seeds live in 1 to 1000000006, so every accepted seed survives a save.
norm_seed : U64 -> U64
norm_seed = |seed| {
    r = seed % 1000000007
    if r == 0 { 1 } else { r }
}

new_match : U64, U64, U64, Str -> Model
new_match = |seed, players, stack, viewer| {
    blank = {
        seed: seed,
        players: players,
        start_stack: stack,
        hand_no: 0,
        button: players - 1,
        deck: [],
        commit: "",
        stacks: List.map(seq(players), |_| stack),
        bets: List.map(seq(players), |_| 0),
        contrib: List.map(seq(players), |_| 0),
        in_hand: List.map(seq(players), |_| Bool.False),
        folded: List.map(seq(players), |_| Bool.False),
        allin: List.map(seq(players), |_| Bool.False),
        acted: List.map(seq(players), |_| Bool.False),
        phase: "preflop",
        turn: 0,
        current_bet: 0,
        min_raise: big_blind,
        winner: 99,
        viewer: viewer,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Seats ---------------------------------------------------------------------

flag : List(Bool), U64 -> Bool
flag = |flags, idx| List.get(flags, idx) ?? Bool.False

## A seat still holding cards this hand.
contending : Model, U64 -> Bool
contending = |model, s| flag(model.in_hand, s) and !flag(model.folded, s)

## A seat that can still put chips in.
can_act : Model, U64 -> Bool
can_act = |model, s| contending(model, s) and !flag(model.allin, s)

## The first seat clockwise after `from` for which `pred` holds, or 99.
next_seat : Model, U64, (U64 -> Bool) -> U64
next_seat = |model, from, pred| {
    n = model.players
    List.fold(seq(n), 99, |found, k| {
        s = (from + 1 + k) % n
        if found == 99 and pred(s) { s } else { found }
    })
}

seats : Model -> List(U64)
seats = |model| seq(model.players)

total : List(U64) -> U64
total = |list| List.fold(list, 0, |acc, x| acc + x)

pot : Model -> U64
pot = |model| total(model.contrib)

# --- Dealing -------------------------------------------------------------------

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 13) }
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
commitment = |hand_no, cards| sha256_hex(Str.to_utf8("holdem hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## Seat `s` holds deck cards `2s` and `2s + 1`; the board is cards 12 to 16.
hole : Model, U64 -> List(U64)
hole = |model, s| List.sublist(model.deck, { start: 2 * s, len: 2 })

## The board cards dealt so far.
board : Model -> List(U64)
board = |model| {
    shown = if model.phase == "flop" { 3 } else if model.phase == "turn" { 4 } else if model.phase == "river" or model.phase == "showdown" { 5 } else { 0 }
    List.sublist(model.deck, { start: 12, len: shown })
}

## Deal the next hand to every seat with chips, move the button and post the
## blinds.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    in_hand = List.map(seats(model), |s| at(model.stacks, s) > 0)
    fresh = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commitment(hand_no, deck),
        bets: List.map(seats(model), |_| 0),
        contrib: List.map(seats(model), |_| 0),
        in_hand: in_hand,
        folded: List.map(seats(model), |_| Bool.False),
        allin: List.map(seats(model), |_| Bool.False),
        acted: List.map(seats(model), |_| Bool.False),
        phase: "preflop",
        current_bet: 0,
        min_raise: big_blind,
    }
    button = next_seat(fresh, model.button, |s| flag(in_hand, s))
    active = List.count_if(in_hand, |b| b)
    sb = if active == 2 { button } else { next_seat(fresh, button, |s| flag(in_hand, s)) }
    bb = next_seat(fresh, sb, |s| flag(in_hand, s))
    posted = post(post({ ..fresh, button: button }, sb, small_blind), bb, big_blind)
    blinds = { ..posted, current_bet: bring_in("preflop", posted.bets) }
    logged = log(blinds, "hand ${U64.to_str(hand_no)} button ${seat_name(button)}, blinds ${seat_name(sb)} ${U64.to_str(at(blinds.bets, sb))} and ${seat_name(bb)} ${U64.to_str(at(blinds.bets, bb))}, deck commitment ${blinds.commit}")
    settle({ ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} button ${seat_name(button)}" }, bb)
}

## Move up to `amount` from a seat's stack into its bet.
post : Model, U64, U64 -> Model
post = |model, s, amount| {
    stack = at(model.stacks, s)
    paid = if amount > stack { stack } else { amount }
    {
        ..model,
        stacks: put_at(model.stacks, s, stack - paid),
        bets: put_at(model.bets, s, at(model.bets, s) + paid),
        contrib: put_at(model.contrib, s, at(model.contrib, s) + paid),
        allin: if paid == stack { put_at(model.allin, s, Bool.True) } else { model.allin },
    }
}

# --- Betting -------------------------------------------------------------------

## The betting round is over when every seat that can act has acted and
## matched the bet, or when at most one such seat is left and it has matched.
round_complete : Model -> Bool
round_complete = |model| {
    actors = List.keep_if(seats(model), |s| can_act(model, s))
    pending = List.keep_if(actors, |s| !flag(model.acted, s) or at(model.bets, s) < model.current_bet)
    if List.is_empty(pending) {
        Bool.True
    } else if List.len(actors) == 1 {
        at(model.bets, List.first(actors) ?? 0) >= model.current_bet
    } else {
        Bool.False
    }
}

## After a deal or an action: end the hand, move to the next street, or hand
## the turn to the next seat that has to act.
settle : Model, U64 -> Model
settle = |model, last| {
    left = List.keep_if(seats(model), |s| contending(model, s))
    if List.len(left) == 1 {
        win_by_fold(model, List.first(left) ?? 0)
    } else if round_complete(model) {
        if model.phase == "river" {
            showdown(model)
        } else {
            next_phase = List.get(streets, street_index(model.phase) + 1) ?? "river"
            moved = {
                ..model,
                phase: next_phase,
                bets: List.map(seats(model), |_| 0),
                acted: List.map(seats(model), |_| Bool.False),
                current_bet: 0,
                min_raise: big_blind,
            }
            shown = board(moved)
            new_cards = if next_phase == "flop" { shown } else { List.drop_first(shown, List.len(shown) - 1) }
            logged = log(moved, "${next_phase} ${deck_text(new_cards)}, board ${deck_text(shown)}, pot ${U64.to_str(pot(moved))}")
            settle({ ..logged, last_msg: Str.concat(model.last_msg, " ${shout(next_phase)} ${deck_text(shown)}") }, model.button)
        }
    } else {
        { ..model, turn: next_seat(model, last, |s| can_act(model, s) and (!flag(model.acted, s) or at(model.bets, s) < model.current_bet)) }
    }
}

## The word for a street or an action as it opens a status message.
shout : Str -> Str
shout = |word| bytes_to_str(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

street_index : Str -> U64
street_index = |phase| List.fold(seq(4), 0, |found, i| if (List.get(streets, i) ?? "") == phase { i } else { found })

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "fold" => act(model, "fold", 0)
        "check" => act(model, "check", 0)
        "call" => act(model, "call", 0)
        "allin" => act(model, "allin", 0)
        "bet" => act(model, "bet", parse_u64_or(arg(cmd.args, 0), 0))
        "raise" => act(model, "raise", parse_u64_or(arg(cmd.args, 0), 0))
        "new" => handle_new(model, cmd.args)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE holdem" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1..p6|spectator | fold | check | call | bet <amount> | raise <total> | allin | new <seed> [players 2-6] [stack] | quit. Chips are play chips only."

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if seat_index(who) < model.players or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = parse_u64_or(arg(args, 0), 0)
    players = if List.len(args) >= 2 { parse_u64_or(arg(args, 1), 0) } else { default_players }
    stack = if List.len(args) >= 3 { parse_u64_or(arg(args, 2), 0) } else { default_stack }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if players < 2 or players > 6 {
        { ..model, last_msg: "ERROR: invalid_players" }
    } else if stack < 100 or stack > 100000 {
        { ..model, last_msg: "ERROR: invalid_stack" }
    } else {
        viewer = if model.viewer == "spectator" or seat_index(model.viewer) < players { model.viewer } else { "p1" }
        fresh = new_match(norm_seed(seed), players, stack, viewer)
        { ..fresh, last_msg: "NEW match players=${U64.to_str(players)} stack=${U64.to_str(stack)} ${fresh.last_msg}" }
    }
}

## Why `seat` may not take `action` with `amount` now, or `""`.
refusal : Model, U64, Str, U64 -> Str
refusal = |model, seat, action, amount| {
    owed = model.current_bet - at(model.bets, seat)
    stack = at(model.stacks, seat)
    if action == "check" and owed > 0 {
        "cannot_check_facing ${U64.to_str(owed)}"
    } else if action == "call" and owed == 0 {
        "nothing_to_call"
    } else if action == "bet" and model.current_bet > 0 {
        "already_a_bet use raise"
    } else if action == "bet" and (amount == 0 or amount > stack or (amount < big_blind and amount < stack)) {
        "invalid_bet min ${U64.to_str(big_blind)} max ${U64.to_str(stack)}"
    } else if action == "raise" and model.current_bet == 0 {
        "no_bet use bet"
    } else if (action == "raise" or (action == "allin" and at(model.bets, seat) + stack > model.current_bet)) and !may_raise(model, seat) {
        "raising_not_reopened call or fold"
    } else if action == "raise" and amount <= model.current_bet {
        "invalid_raise min ${U64.to_str(model.current_bet + model.min_raise)}"
    } else if action == "raise" and amount - at(model.bets, seat) > stack {
        "raise_over_stack max ${U64.to_str(at(model.bets, seat) + stack)}"
    } else if action == "raise" and amount < model.current_bet + model.min_raise and amount - at(model.bets, seat) < stack {
        "raise_too_small min ${U64.to_str(model.current_bet + model.min_raise)}"
    } else {
        ""
    }
}

act : Model, Str, U64 -> Model
act = |model, action, amount| {
    seat = seat_index(model.viewer)
    if seat >= model.players {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else {
        problem = refusal(model, seat, action, amount)
        if problem != "" {
            { ..model, last_msg: "ERROR: ${problem}" }
        } else {
            outcome = apply(model, seat, action, amount)
            settle({ ..outcome.model, acted: put_at(outcome.model.acted, seat, Bool.True), last_msg: "${shout(action)} ${seat_name(seat)}${outcome.note}" }, seat)
        }
    }
}

## Carry out a checked action and log it.
apply : Model, U64, Str, U64 -> { model : Model, note : Str }
apply = |model, seat, action, amount| {
    stack = at(model.stacks, seat)
    owed = model.current_bet - at(model.bets, seat)
    if action == "fold" {
        { model: log({ ..model, folded: put_at(model.folded, seat, Bool.True) }, "${seat_name(seat)} folds"), note: "" }
    } else if action == "check" {
        { model: log(model, "${seat_name(seat)} checks"), note: "" }
    } else if action == "call" {
        paid = if owed > stack { stack } else { owed }
        posted = post(model, seat, paid)
        { model: log(posted, "${seat_name(seat)} calls ${U64.to_str(paid)}"), note: " ${U64.to_str(paid)}" }
    } else {
        target = if action == "allin" { at(model.bets, seat) + stack } else { amount }
        posted = post(model, seat, target - at(model.bets, seat))
        raised = target > model.current_bet
        full = target >= model.current_bet + model.min_raise
        reopened = if raised and full { List.map_with_index(posted.acted, |a, i| if i == seat { a } else { Bool.False }) } else { posted.acted }
        next = {
            ..posted,
            current_bet: if raised { target } else { model.current_bet },
            min_raise: if raised and full { target - model.current_bet } else { model.min_raise },
            acted: reopened,
        }
        word = if action == "allin" { "goes all in to" } else if model.current_bet == 0 { "bets" } else { "raises to" }
        { model: log(next, "${seat_name(seat)} ${word} ${U64.to_str(target)}"), note: " ${U64.to_str(target)}" }
    }
}

# --- Ending a hand --------------------------------------------------------------

## Everyone else folded: the last seat takes the pot without showing.
win_by_fold : Model, U64 -> Model
win_by_fold = |model, s| {
    amount = pot(model)
    paid = log({ ..model, stacks: put_at(model.stacks, s, at(model.stacks, s) + amount) }, "${seat_name(s)} wins ${U64.to_str(amount)} uncontested")
    end_hand(paid, "${seat_name(s)} wins ${U64.to_str(amount)}")
}

## One layer of the pot: its size and the seats that can win it.
Layer : { amount : U64, eligible : List(U64) }

## Split the pot into layers at each distinct contribution, so an all-in
## seat can win only what every seat matched up to its own stake.
layers : Model -> List(Layer)
layers = |model| {
    levels = List.fold(model.contrib, [], |acc, c| if c == 0 or holds(acc, c) { acc } else { insert_sorted(acc, c) })
    built = List.fold(levels, { prev: 0, out: [] }, |acc, level| {
        amount = List.fold(model.contrib, 0, |sum, c| sum + min_u64(c, level) - min_u64(c, acc.prev))
        eligible = List.keep_if(seats(model), |s| contending(model, s) and at(model.contrib, s) >= level)
        { prev: level, out: List.append(acc.out, { amount: amount, eligible: eligible }) }
    })
    built.out
}

insert_sorted : List(U64), U64 -> List(U64)
insert_sorted = |list, x| {
    before = List.keep_if(list, |y| y < x)
    after = List.keep_if(list, |y| y > x)
    List.concat(List.append(before, x), after)
}

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

## Seats in order starting left of the button, for the odd chip.
from_button : Model -> List(U64)
from_button = |model| List.map(seats(model), |k| (model.button + 1 + k) % model.players)

## Award each layer to the best hand among its eligible seats.
award : Model, List(Layer), List(U64) -> { stacks : List(U64), lines : List(Str) }
award = |model, pots, scores| {
    contenders = List.keep_if(seats(model), |s| contending(model, s))
    List.fold(pots, { stacks: model.stacks, lines: [] }, |acc, layer| {
        eligible = if List.is_empty(layer.eligible) { contenders } else { layer.eligible }
        best = List.fold(eligible, 0, |b, s| if at(scores, s) > b { at(scores, s) } else { b })
        winners = List.keep_if(from_button(model), |s| holds(eligible, s) and at(scores, s) == best)
        count = List.len(winners)
        share = if count == 0 { 0 } else { layer.amount / count }
        extra = if count == 0 { 0 } else { layer.amount - share * count }
        first = List.first(winners) ?? 0
        stacks = List.fold(winners, acc.stacks, |st, s| {
            bonus = if s == first { extra } else { 0 }
            put_at(st, s, at(st, s) + share + bonus)
        })
        names = Str.join_with(List.map(winners, seat_name), ",")
        { stacks: stacks, lines: List.append(acc.lines, "${names} wins ${U64.to_str(layer.amount)}") }
    })
}

## Show every remaining hand and award the pots.
showdown : Model -> Model
showdown = |model| {
    at_river = { ..model, phase: "river" }
    cards = board(at_river)
    contenders = List.keep_if(seats(model), |s| contending(model, s))
    scores = List.map(seats(model), |s| if contending(model, s) { best_score(List.concat(hole(model, s), cards)) } else { 0 })
    shown = List.fold(contenders, model, |m, s| log(m, "${seat_name(s)} shows ${deck_text(hole(model, s))}: ${hand_name(at(scores, s))}"))
    result = award(model, layers(model), scores)
    paid = List.fold(result.lines, { ..shown, stacks: result.stacks }, |m, line| log(m, line))
    end_hand(paid, Str.join_with(result.lines, "; "))
}

## Reveal the deck, then deal the next hand or end the match.
end_hand : Model, Str -> Model
end_hand = |model, summary| {
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    cleared = {
        ..model,
        bets: List.map(seats(model), |_| 0),
        contrib: List.map(seats(model), |_| 0),
        current_bet: 0,
    }
    revealed = log(cleared, "hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}")
    stacks_text = Str.join_with(List.map(seats(model), |s| "${seat_name(s)}=${U64.to_str(at(model.stacks, s))}"), " ")
    logged = log(revealed, "hand ${hand} stacks ${stacks_text}")
    alive = List.keep_if(seats(model), |s| at(model.stacks, s) > 0)
    if List.len(alive) <= 1 {
        champion = List.first(alive) ?? 0
        final = log({ ..logged, phase: "over", winner: champion, in_hand: List.map(seats(model), |_| Bool.False) }, "match over, ${seat_name(champion)} won")
        { ..final, last_msg: "OVER ${seat_name(champion)} won. ${summary}. commitment ${check}" }
    } else {
        next = deal(logged)
        { ..next, last_msg: "HAND ${hand} ${summary}. commitment ${check}. ${next.last_msg}" }
    }
}

# --- Hand ranking ---------------------------------------------------------------

category_names : List(Str)
category_names = ["high card", "pair", "two pair", "three of a kind", "straight", "flush", "full house", "four of a kind", "straight flush"]

category_base : U64
category_base = 371293

## The score of the best five cards among up to seven: a category times
## 13^5, plus the ranks that break ties within it.
best_score : List(U64) -> U64
best_score = |cards| List.fold(choose(cards, 5), 0, |best, five| {
    score = score_five(five)
    if score > best { score } else { best }
})

choose : List(U64), U64 -> List(List(U64))
choose = |items, k| {
    if k == 0 {
        [[]]
    } else {
        match List.first(items) {
            Err(_) => []
            Ok(head) => {
                rest = List.drop_first(items, 1)
                with_head = List.map(choose(rest, k - 1), |c| List.prepend(c, head))
                List.concat(with_head, choose(rest, k))
            }
        }
    }
}

score_five : List(U64) -> U64
score_five = |five| {
    counts = List.map(seq(13), |r| List.count_if(five, |c| rank(c) == r))
    high_first = List.map(seq(13), |i| 12 - i)
    ordered = List.fold([4, 3, 2, 1], [], |acc, n| List.concat(acc, List.keep_if(high_first, |r| at(counts, r) == n)))
    distinct_ranks = List.count_if(counts, |n| n > 0)
    top = List.first(ordered) ?? 0
    low = List.fold(ordered, 12, |acc, r| if r < acc { r } else { acc })
    flush = List.all(five, |c| suit(c) == suit(List.first(five) ?? 0))
    straight_high = if distinct_ranks == 5 and top - low == 4 {
        top
    } else if distinct_ranks == 5 and at(counts, 12) == 1 and at(counts, 0) == 1 and at(counts, 1) == 1 and at(counts, 2) == 1 and at(counts, 3) == 1 {
        3
    } else {
        99
    }
    straight = straight_high != 99
    quads = List.any(counts, |c| c == 4)
    trips = List.any(counts, |c| c == 3)
    pairs = List.count_if(counts, |c| c == 2)
    category = if straight and flush {
        8
    } else if quads {
        7
    } else if trips and pairs >= 1 {
        6
    } else if flush {
        5
    } else if straight {
        4
    } else if trips {
        3
    } else if pairs == 2 {
        2
    } else if pairs == 1 {
        1
    } else {
        0
    }
    breakers = if straight { [straight_high] } else { ordered }
    padded = List.concat(breakers, List.map(seq(5 - List.len(breakers)), |_| 0))
    category * category_base + List.fold(padded, 0, |acc, r| acc * 13 + r)
}

hand_name : U64 -> Str
hand_name = |score| List.get(category_names, score / category_base) ?? "?"

# --- Projection -----------------------------------------------------------------

seat_line : Model, U64 -> Str
seat_line = |model, s| {
    state = if !flag(model.in_hand, s) {
        if at(model.stacks, s) == 0 { " out" } else { " waiting" }
    } else if flag(model.folded, s) {
        " folded"
    } else if flag(model.allin, s) {
        " all-in"
    } else {
        ""
    }
    button = if s == model.button and model.phase != "over" { " (button)" } else { "" }
    "${seat_name(s)}${button}: stack ${U64.to_str(at(model.stacks, s))} bet ${U64.to_str(at(model.bets, s))}${state}"
}

## A seat that has acted may raise again only after a full raise, which
## clears its `acted` flag; a short all-in leaves the flag set.
may_raise : Model, U64 -> Bool
may_raise = |model, seat| model.current_bet == 0 or !flag(model.acted, seat)

## The bet to match: preflop it is never below the big blind, even when the
## big blind posted short.
bring_in : Str, List(U64) -> U64
bring_in = |phase, bets| {
    top = List.fold(bets, 0, |acc, b| if b > acc { b } else { acc })
    if phase == "preflop" and top > 0 and top < big_blind { big_blind } else { top }
}

## What `seat` may do on its turn.
options : Model, U64 -> Str
options = |model, s| {
    owed = model.current_bet - at(model.bets, s)
    stack = at(model.stacks, s)
    main = if owed == 0 { "check" } else { "call ${U64.to_str(if owed > stack { stack } else { owed })}" }
    more = if stack <= owed or !may_raise(model, s) {
        ""
    } else if model.current_bet == 0 and stack <= big_blind {
        " | bet ${U64.to_str(stack)}"
    } else if model.current_bet == 0 {
        " | bet ${U64.to_str(big_blind)}-${U64.to_str(stack)}"
    } else {
        " | raise ${U64.to_str(min_u64(model.current_bet + model.min_raise, at(model.bets, s) + stack))}-${U64.to_str(at(model.bets, s) + stack)}"
    }
    shove = if stack > owed and !may_raise(model, s) { "" } else { " | allin" }
    "fold | ${main}${more}${shove}"
}

## The lines one viewer may see: only that seat's hole cards.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    cards = board(model)
    board_text = if List.is_empty(cards) { "(none)" } else { deck_text(cards) }
    public = List.concat(
        ["board: ${board_text}", "pot: ${U64.to_str(pot(model))}"],
        List.map(seats(model), |s| seat_line(model, s)),
    )
    if idx >= model.players or !flag(model.in_hand, idx) {
        public
    } else {
        mine = hole(model, idx)
        made = if List.len(cards) >= 3 { ", ${hand_name(best_score(List.concat(mine, cards)))}" } else { "" }
        own = ["your cards: ${deck_text(mine)}${made}"]
        prompt = if model.turn == idx and can_act(model, idx) and model.phase != "over" { ["your turn: ${options(model, idx)}"] } else { [] }
        List.concat(List.concat(own, prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "winner=${seat_name(model.winner)}" } else { "turn=${seat_name(model.turn)} to_call=${U64.to_str(model.current_bet)}" }
    "HOLDEM viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} pot=${U64.to_str(pot(model))} blinds=${U64.to_str(small_blind)}/${U64.to_str(big_blind)}"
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
        Ui.page("Texas Hold'em", [
            Ui.heading(1, "Texas Hold'em as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("holdem", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Texas Hold'em", root, [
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

## Records carry only public facts: stacks, bets, the board, the pot, the
## commitment and the journal, whose reveal comes after the hand ends.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("holdem") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "button", value: RocJson.String(seat_name(model.button)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "board", value: RocJson.String(deck_text(board(model))) },
    { key: "pot", value: num(pot(model)) },
    { key: "stacks", value: RocJson.Array(List.map(model.stacks, num)) },
    { key: "bets", value: RocJson.Array(List.map(model.bets, num)) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("holdem") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seats(model), |s| RocJson.String(seat_name(s)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { seat_name(model.winner) } else { "in_progress" }) },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

flags_text : List(Bool) -> Str
flags_text = |flags| Str.join_with(List.map(flags, |b| if b { "1" } else { "0" }), "")

parse_flags : Str -> List(Bool)
parse_flags = |text| List.map(Str.to_utf8(text), |b| b == 49)

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("HOLDEM1") },
    { key: "seed", value: num(model.seed) },
    { key: "players", value: num(model.players) },
    { key: "start_stack", value: num(model.start_stack) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "button", value: num(model.button) },
    { key: "stacks", value: RocJson.Array(List.map(model.stacks, num)) },
    { key: "bets", value: RocJson.Array(List.map(model.bets, num)) },
    { key: "contrib", value: RocJson.Array(List.map(model.contrib, num)) },
    { key: "in_hand", value: RocJson.String(flags_text(model.in_hand)) },
    { key: "folded", value: RocJson.String(flags_text(model.folded)) },
    { key: "allin", value: RocJson.String(flags_text(model.allin)) },
    { key: "acted", value: RocJson.String(flags_text(model.acted)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: num(model.turn) },
    { key: "current_bet", value: num(model.current_bet) },
    { key: "min_raise", value: num(model.min_raise) },
    { key: "winner", value: num(model.winner) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## A restore rebuilds the deck and its commitment from the seed and hand
## number, so hole cards are always the dealer's own, and refuses a
## snapshot whose chips do not add up to the starting stacks.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "HOLDEM1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            players = json_u64_or(obj, "players", 0)
            start_stack = json_u64_or(obj, "start_stack", 0)
            hand_no = json_u64_or(obj, "hand_no", 0)
            phase = json_str_or(obj, "phase", "")
            viewer = json_str_or(obj, "viewer", "p1")
            stacks = List.map(json_array(obj, "stacks"), json_num)
            bets = List.map(json_array(obj, "bets"), json_num)
            contrib = List.map(json_array(obj, "contrib"), json_num)
            in_hand = parse_flags(json_str_or(obj, "in_hand", ""))
            folded = parse_flags(json_str_or(obj, "folded", ""))
            allin = parse_flags(json_str_or(obj, "allin", ""))
            acted = parse_flags(json_str_or(obj, "acted", ""))
            header_ok = seed > 0 and seed < 1000000007 and players >= 2 and players <= 6 and start_stack >= 100 and start_stack <= 100000 and hand_no >= 1 and hand_no <= 100000
            phase_ok = List.any(["preflop", "flop", "turn", "river", "over"], |p| p == phase)
            shape_ok = List.all([List.len(stacks), List.len(bets), List.len(contrib), List.len(in_hand), List.len(folded), List.len(allin), List.len(acted)], |n| n == players)
            if !header_ok or !phase_ok or !shape_ok {
                init(0)
            } else if total(stacks) + total(contrib) != players * start_stack or !List.all(seq(players), |s| at(bets, s) <= at(contrib, s)) {
                init(0)
            } else {
                saved_raise = json_u64_or(obj, "min_raise", 0)
                deck = shuffled(seed, hand_no)
                base = new_match(seed, players, start_stack, "p1")
                {
                    ..base,
                    hand_no: hand_no,
                    button: json_u64_or(obj, "button", 0) % players,
                    deck: deck,
                    commit: commitment(hand_no, deck),
                    stacks: stacks,
                    bets: bets,
                    contrib: contrib,
                    in_hand: in_hand,
                    folded: folded,
                    allin: allin,
                    acted: acted,
                    phase: phase,
                    turn: json_u64_or(obj, "turn", 0) % players,
                    current_bet: bring_in(phase, bets),
                    min_raise: if saved_raise < big_blind or saved_raise > players * start_stack { big_blind } else { saved_raise },
                    winner: json_u64_or(obj, "winner", 99),
                    viewer: if seat_index(viewer) < players or viewer == "spectator" { viewer } else { "p1" },
                    journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY holdem")),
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

cards_of : Str -> List(U64)
cards_of = |text| List.map(Str.split_on(text, " "), parse_card)

score_of : Str -> U64
score_of = |text| best_score(cards_of(text))

chips : Model -> U64
chips = |model| total(model.stacks) + pot(model)

## The seat on turn calls or checks until the hand number changes.
passive : Model, U64 -> Model
passive = |model, count| {
    if count == 0 or model.phase == "over" {
        model
    } else {
        seat = model.turn
        word = if model.current_bet > at(model.bets, seat) { "call" } else { "check" }
        passive(run(model, ["as ${seat_name(seat)}", word]), count - 1)
    }
}

play_hand : Model -> Model
play_hand = |model| {
    start = model.hand_no
    List.fold(seq(40), model, |m, _| if m.hand_no == start and m.phase != "over" { passive(m, 1) } else { m })
}

## The seat on turn calls an all-in or goes all in, until the match ends.
shove : Model, U64 -> Model
shove = |model, count| {
    if count == 0 or model.phase == "over" {
        model
    } else {
        seat = model.turn
        word = if model.current_bet > at(model.bets, seat) { "call" } else { "allin" }
        shove(run(model, ["as ${seat_name(seat)}", word]), count - 1)
    }
}

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

expect List.all(seq(52), |c| parse_card(card_name(c)) == c)

# Hand categories rank in order.
expect {
    ladder = [
        "2C 7D 9S JH KC",
        "2C 2D 9S JH KC",
        "2C 2D 9S 9H KC",
        "2C 2D 2S JH KC",
        "3C 4D 5S 6H 7C",
        "2C 7C 9C JC KC",
        "2C 2D 2S KH KC",
        "2C 2D 2S 2H KC",
        "9H TH JH QH KH",
    ]
    scores = List.map(ladder, score_of)
    names = List.map(scores, hand_name)
    List.all(seq(8), |i| at(scores, i) < at(scores, i + 1))
    and names == category_names
}

# The wheel is the lowest straight, kickers break ties, and the best five of
# seven are found.
expect score_of("AC 2D 3S 4H 5C") < score_of("2C 3D 4S 5H 6C")
expect score_of("AC 2D 3S 4H 5C") > score_of("AC AD KS QH JC")
expect score_of("AC AD KS 7H 4C") > score_of("AC AH QS JH TC")
expect score_of("AC AD KS 7H 4C") == score_of("AS AH KD 7C 4D")
expect score_of("2H 7H 9H JH KH AC AD") == score_of("2H 7H 9H JH KH")
expect hand_name(score_of("TS JS QS KS AS 2C 2D")) == "straight flush"

# The deal: blinds left of the button, the next seat acts, the commitment
# matches the deck, and every chip is accounted for.
expect {
    m = init(7)
    List.len(m.deck) == 52
    and distinct(m.deck) == 52
    and m.commit == commitment(1, m.deck)
    and m.button == 0
    and m.bets == [0, 10, 20, 0]
    and m.turn == 3
    and m.current_bet == 20
    and chips(m) == 4000
    and snapshot(init(7)) == snapshot(m)
}

# Heads-up, the button posts the small blind and acts first before the flop.
expect {
    m = run(init(7), ["new 5 2"])
    m.players == 2 and m.button == 0 and m.bets == [10, 20] and m.turn == 0
}

# Each seat sees only its own hole cards; a spectator sees none, and the
# records carry none.
expect {
    m = init(7)
    mine = projection(m, "p1")
    theirs = hole(m, 1)
    List.any(mine, |l| l == "your cards: ${deck_text(hole(m, 0))}")
    and !List.any(mine, |l| List.any(theirs, |c| Str.contains(l, card_name(c))))
    and !List.any(projection(m, "spectator"), |l| Str.starts_with(l, "your cards"))
    and !List.any(List.concat(hole(m, 0), theirs), |c| Str.contains(records(m), card_name(c)))
}

# Commands out of turn or against the rules are refused with a reason.
expect {
    m = init(7)
    run(m, ["fold"]).last_msg == "ERROR: not_your_turn p4"
    and run(m, ["as p4", "check"]).last_msg == "ERROR: cannot_check_facing 20"
    and run(m, ["as p4", "bet 50"]).last_msg == "ERROR: already_a_bet use raise"
    and run(m, ["as p4", "raise 30"]).last_msg == "ERROR: raise_too_small min 40"
    and run(m, ["as p4", "raise 5000"]).last_msg == "ERROR: raise_over_stack max 1000"
    and run(m, ["as spectator", "call"]).last_msg == "ERROR: spectator_cannot_act"
    and run(m, ["as p9"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["new 3 7"]).last_msg == "ERROR: invalid_players"
}

# A raise reopens the betting and sets the next minimum raise.
expect {
    m = run(init(7), ["as p4", "raise 60"])
    m.current_bet == 60 and m.min_raise == 40 and m.turn == 0
    and run(m, ["as p1", "raise 90"]).last_msg == "ERROR: raise_too_small min 100"
}

# A hand checked down to the showdown reveals the deck against its
# commitment, keeps every chip, and deals the next hand with the button moved.
expect {
    m = play_hand(init(7))
    m.hand_no == 2
    and chips(m) == 4000
    and m.button == 1
    and List.any(m.journal, |l| Str.contains(l, "hand 1 reveal deck") and Str.contains(l, "commitment ok"))
    and List.any(m.journal, |l| Str.contains(l, "shows"))
}

# The board grows street by street, and a seat sees its made hand.
expect {
    m = run(init(7), ["as p4", "call", "as p1", "call", "as p2", "call", "as p3", "check"])
    m.phase == "flop"
    and List.len(board(m)) == 3
    and m.turn == 1
    and List.any(projection(m, "p2"), |l| Str.starts_with(l, "your cards") and Str.contains(l, ", "))
}

# Everyone folds to the big blind, who takes the blinds without showing.
expect {
    m = run(init(7), ["as p4", "fold", "as p1", "fold", "as p2", "fold"])
    m.hand_no == 2
    and at(m.stacks, 2) + at(m.bets, 2) == 1010
    and at(m.stacks, 1) == 990
    and chips(m) == 4000
    and !List.any(m.journal, |l| Str.contains(l, "shows"))
}

# Side pots: an all-in seat wins only what every seat matched.
expect {
    base = { ..init(7), stacks: [0, 0, 0, 0], contrib: [100, 300, 300, 0], in_hand: [Bool.True, Bool.True, Bool.True, Bool.False], folded: [Bool.False, Bool.False, Bool.False, Bool.False] }
    pots = layers(base)
    List.map(pots, |p| p.amount) == [300, 400]
    and award(base, pots, [5, 3, 4, 0]).stacks == [300, 0, 400, 0]
}

# A split pot gives the odd chip to the first winner left of the button, and
# a folded seat's chips stay in the pot.
expect {
    base = { ..init(7), stacks: [0, 0, 0, 0], contrib: [100, 100, 100, 1], in_hand: [Bool.True, Bool.True, Bool.True, Bool.True], folded: [Bool.False, Bool.False, Bool.False, Bool.True] }
    award(base, layers(base), [5, 5, 4, 0]).stacks == [150, 151, 0, 0]
}

# Snapshots round-trip, rebuild the same deck, and refuse chips that do not
# add up.
expect {
    m = run(init(7), ["as p4", "raise 60", "as p1", "call"])
    back = restore(snapshot(m))
    snapshot(back) == snapshot(m)
    and back.deck == m.deck
    and restore(snapshot({ ..m, stacks: put_at(m.stacks, 0, 5000) })).seed == 1
    and restore("junk").seed == 1
}

# All in every hand until one seat holds every chip.
expect {
    m = shove(run(init(7), ["new 3 2 100"]), 400)
    m.phase == "over"
    and at(m.stacks, m.winner) == 200
    and run(m, ["as p1", "check"]).last_msg == "ERROR: match_over"
    and Str.contains(records(m), "\"outcome\"")
}

# Every accepted seed survives a save, and a new match keeps a spectator.
expect {
    m = run(init(7), ["new 1000000007 2 100"])
    back = restore(snapshot(m))
    m.seed == 1 and back.players == 2 and back.start_stack == 100
    and run(init(7), ["as spectator", "new 7 2 100"]).viewer == "spectator"
    and run(init(7), ["as p4", "new 7 2 100"]).viewer == "p1"
}

# A short all-in does not reopen raising for a seat that already acted, but
# that seat may still call.
expect {
    start = init(7)
    m = run({ ..start, stacks: put_at(start.stacks, 0, 80) }, ["as p4", "raise 60", "as p1", "allin", "as p2", "call", "as p3", "call"])
    m.turn == 3
    and m.current_bet == 80
    and run(m, ["as p4", "raise 200"]).last_msg == "ERROR: raising_not_reopened call or fold"
    and run(m, ["as p4", "allin"]).last_msg == "ERROR: raising_not_reopened call or fold"
    and options(m, 3) == "fold | call 20"
    and run(m, ["as p4", "call"]).phase == "flop"
}

# Preflop the bet to match stays at the big blind when the big blind posts
# short, and a stack below the big blind is offered its one legal bet.
expect {
    start = init(7)
    flop = { ..start, phase: "flop", current_bet: 0, bets: [0, 0, 0, 0], acted: [Bool.False, Bool.False, Bool.False, Bool.False], stacks: put_at(start.stacks, 0, 15) }
    bring_in("preflop", [10, 15, 0, 0]) == 20
    and bring_in("preflop", [10, 20, 60, 0]) == 60
    and bring_in("flop", [0, 15, 0, 0]) == 15
    and options(flop, 0) == "fold | check | bet 15 | allin"
}

# A restore keeps a saved minimum raise that the table's chips can cover.
expect {
    m = init(7)
    restore(snapshot({ ..m, min_raise: 3000 })).min_raise == 3000
    and restore(snapshot({ ..m, min_raise: 5000 })).min_raise == 20
}
