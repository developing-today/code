import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Sha256
import cards.Cards
import kit.Panel

## holdem: Texas Hold'em for 2 to 6 seats with play chips, per-viewer hole
## cards, side pots and a committed deck revealed after every hand.
##
## Solo by default: you are `p1` against deterministic CPU seats that decide
## from their own hole cards, the board and public betting only, never from
## another seat's hidden cards. `hotseat` restores pass-and-play for every
## seat, `solo` returns to the CPU table. Take every chip to win the match;
## busting ends it. `next` after the match starts the next level with the
## blinds doubled per level, `restart` replays the same setup and level
## with a fresh deal. Bare `bet` bets half the pot and bare `raise` makes
## the minimum raise, so the button row in the view drives the whole game.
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
    cpu : Bool,
    human : U64,
    level : U64,
    wins : List(U64),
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
init = |seed| new_match(norm_seed(seed), default_players, default_stack, "p1", Bool.True, 0, 1)

## Blinds grow with the match level: level 1 is 10/20, each `next` level
## multiplies them, capped at sixteen times so a deep run stays playable.
blind_mult : U64 -> U64
blind_mult = |level| if level == 0 { 1 } else if level > 16 { 16 } else { level }

sb_for_level : U64 -> U64
sb_for_level = |level| small_blind * blind_mult(level)

bb_for_level : U64 -> U64
bb_for_level = |level| big_blind * blind_mult(level)

sb_of : Model -> U64
sb_of = |model| sb_for_level(model.level)

bb_of : Model -> U64
bb_of = |model| bb_for_level(model.level)

## A fresh deterministic seed for a restart or the next level, derived from
## the match so far so the same history always deals the same rematch.
derived_seed : Model -> U64
derived_seed = |model| norm_seed(model.seed + model.hand_no * 7919 + model.steps * 131 + model.level * 104729 + 17)

## Seeds live in 1 to 1000000006, so every accepted seed survives a save.
norm_seed : U64 -> U64
norm_seed = |seed| {
    r = seed % 1000000007
    if r == 0 { 1 } else { r }
}

new_match : U64, U64, U64, Str, Bool, U64, U64 -> Model
new_match = |seed, players, stack, viewer, cpu, human, level| {
    blank = {
        seed: seed,
        players: players,
        start_stack: stack,
        hand_no: 0,
        button: players - 1,
        deck: [],
        commit: "",
        stacks: List.map(RocList.indices(players), |_| stack),
        bets: List.map(RocList.indices(players), |_| 0),
        contrib: List.map(RocList.indices(players), |_| 0),
        in_hand: List.map(RocList.indices(players), |_| Bool.False),
        folded: List.map(RocList.indices(players), |_| Bool.False),
        allin: List.map(RocList.indices(players), |_| Bool.False),
        acted: List.map(RocList.indices(players), |_| Bool.False),
        phase: "preflop",
        turn: 0,
        current_bet: 0,
        min_raise: bb_for_level(level),
        winner: 99,
        viewer: viewer,
        journal: [],
        steps: 0,
        last_msg: "",
        cpu: cpu,
        human: human,
        level: level,
        wins: List.map(RocList.indices(players), |_| 0),
    }
    dealt = deal(blank)
    if cpu { cpu_loop(dealt, 600, "") } else { dealt }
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
    List.fold(RocList.indices(n), 99, |found, k| {
        s = (from + 1 + k) % n
        if found == 99 and pred(s) { s } else { found }
    })
}

seats : Model -> List(U64)
seats = |model| RocList.indices(model.players)

total : List(U64) -> U64
total = |list| List.fold(list, 0, |acc, x| acc + x)

pot : Model -> U64
pot = |model| total(model.contrib)

# --- Dealing -------------------------------------------------------------------

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 13)).deck

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| Sha256.hash_bytes(Str.to_utf8("holdem hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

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
        min_raise: bb_of(model),
    }
    button = next_seat(fresh, model.button, |s| flag(in_hand, s))
    active = List.count_if(in_hand, |b| b)
    sb = if active == 2 { button } else { next_seat(fresh, button, |s| flag(in_hand, s)) }
    bb = next_seat(fresh, sb, |s| flag(in_hand, s))
    posted = post(post({ ..fresh, button: button }, sb, sb_of(model)), bb, bb_of(model))
    blinds = { ..posted, current_bet: bring_in("preflop", posted.bets, bb_of(model)) }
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
        stacks: RocList.replace_at(model.stacks, s, stack - paid),
        bets: RocList.replace_at(model.bets, s, at(model.bets, s) + paid),
        contrib: RocList.replace_at(model.contrib, s, at(model.contrib, s) + paid),
        allin: if paid == stack { RocList.replace_at(model.allin, s, Bool.True) } else { model.allin },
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
                min_raise: bb_of(model),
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
shout = |word| RocText.text_of(List.map(Str.to_utf8(word), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

street_index : Str -> U64
street_index = |phase| List.fold(RocList.indices(4), 0, |found, i| if (List.get(streets, i) ?? "") == phase { i } else { found })

## Lowercase a command word so button labels like `[Call]` and typed
## aliases land on the same canonical command as the tape keys.
lower : Str -> Str
lower = |word| RocText.text_of(List.map(Str.to_utf8(word), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## Plain-word aliases, canonicalised before dispatch so replay and the
## journal only ever see the canonical command.
canonical : Str -> Str
canonical = |word| {
    w = lower(word)
    if w == "f" or w == "muck" {
        "fold"
    } else if w == "k" or w == "x" or w == "pass" {
        "check"
    } else if w == "c" {
        "call"
    } else if w == "b" {
        "bet"
    } else if w == "r" {
        "raise"
    } else if w == "all-in" or w == "all" or w == "shove" or w == "jam" {
        "allin"
    } else if w == "n" or w == "continue" or w == "rematch" {
        "next"
    } else if w == "replay" or w == "reset" {
        "restart"
    } else if w == "cpu" or w == "single" {
        "solo"
    } else if w == "multi" or w == "versus" or w == "vs" {
        "hotseat"
    } else if w == "view" or w == "seat" {
        "as"
    } else if w == "start" {
        "new"
    } else if w == "?" or w == "commands" {
        "help"
    } else if w == "q" or w == "exit" {
        "quit"
    } else {
        w
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    command = canonical(cmd.command)
    args = List.map(cmd.args, lower)
    next = match command {
        "" => model
        "as" => handle_as(model, arg(args, 0))
        "fold" => act(model, "fold", 0)
        "check" => act(model, "check", 0)
        "call" => act(model, "call", 0)
        "allin" => act(model, "allin", 0)
        "bet" => act(model, "bet", amount_for(model, "bet", args))
        "raise" => act(model, "raise", amount_for(model, "raise", args))
        "new" => handle_new(model, args)
        "solo" => handle_solo(model, args)
        "hotseat" => handle_hotseat(model)
        "next" => handle_next(model)
        "restart" => handle_restart(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE holdem" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    advanced = if next.cpu and next.phase != "over" and next.turn != next.human and can_act(next, next.turn) and !Str.starts_with(next.last_msg, "ERROR") and command != "help" and command != "quit" {
        cpu_loop(next, 600, note_of(next))
    } else {
        next
    }
    if command == "" { advanced } else { { ..advanced, steps: advanced.steps + 1 } }
}

## The amount for a bet or raise: a number, `to <number>`, `pot`, `half`,
## `min`, `max`, or nothing for the sensible default (half the pot to bet,
## the minimum to raise), so a bare button press is a complete command.
amount_for : Model, Str, List(Str) -> U64
amount_for = |model, action, args| {
    seat = seat_index(model.viewer)
    who = if seat < model.players { seat } else { model.turn }
    stack = at(model.stacks, who)
    word = arg(args, 0)
    if word == "" {
        if action == "bet" { clamp_u64(pot(model) / 2, bb_of(model), stack) } else { min_u64(model.current_bet + model.min_raise, at(model.bets, who) + stack) }
    } else if word == "to" {
        RocText.digits_u64_or(arg(args, 1), 12, 0)
    } else if word == "pot" {
        if action == "bet" { clamp_u64(pot(model), bb_of(model), stack) } else { model.current_bet + pot(model) }
    } else if word == "half" {
        if action == "bet" { clamp_u64(pot(model) / 2, bb_of(model), stack) } else { model.current_bet + pot(model) / 2 }
    } else if word == "min" {
        if action == "bet" { bb_of(model) } else { model.current_bet + model.min_raise }
    } else if word == "max" or word == "allin" {
        if action == "bet" { stack } else { at(model.bets, who) + stack }
    } else {
        RocText.digits_u64_or(word, 12, 0)
    }
}

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |value, lo, hi| if value < lo { if lo > hi { hi } else { lo } } else if value > hi { hi } else { value }

help_text : Str
help_text = "COMMANDS: fold | check | call | bet [amount|pot|half|min] | raise [total|pot|half|min] | allin (shove) | solo [p1..p6] | hotseat | next (next level after the match) | restart (same setup) | as p1..p6|spectator | new <seed> [players 2-6] [stack] [solo|hotseat] | quit. Goal: take every chip. Chips are play chips only."

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if model.cpu and seat_index(who) < model.players and seat_index(who) != model.human {
        { ..model, last_msg: "ERROR: cpu_hand_hidden you are ${seat_name(model.human)}" }
    } else if seat_index(who) < model.players or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

## Play the human seat against CPU seats, keeping the table size, stack
## and level. `solo p3` moves the human seat.
handle_solo : Model, List(Str) -> Model
handle_solo = |model, args| {
    wanted = seat_index(arg(args, 0))
    human = if wanted < model.players { wanted } else { model.human }
    fresh = new_match(derived_seed(model), model.players, model.start_stack, seat_name(human), Bool.True, human, model.level)
    { ..fresh, last_msg: "SOLO you are ${seat_name(human)} vs CPU, level ${U64.to_str(model.level)} blinds ${U64.to_str(sb_of(model))}/${U64.to_str(bb_of(model))}. ${fresh.last_msg}" }
}

## Pass-and-play: the viewer acts for whichever seat is on turn.
handle_hotseat : Model -> Model
handle_hotseat = |model| {
    viewer = if seat_index(model.viewer) < model.players or model.viewer == "spectator" { model.viewer } else { "p1" }
    fresh = new_match(derived_seed(model), model.players, model.start_stack, viewer, Bool.False, model.human, model.level)
    { ..fresh, last_msg: "HOTSEAT pass and play, level ${U64.to_str(model.level)}. ${fresh.last_msg}" }
}

## Same setup, same level, fresh deal.
handle_restart : Model -> Model
handle_restart = |model| {
    viewer = if model.cpu and seat_index(model.viewer) < model.players and seat_index(model.viewer) != model.human { seat_name(model.human) } else { model.viewer }
    fresh = new_match(derived_seed(model), model.players, model.start_stack, viewer, model.cpu, model.human, model.level)
    { ..fresh, last_msg: "RESTART level ${U64.to_str(model.level)} blinds ${U64.to_str(sb_of(model))}/${U64.to_str(bb_of(model))}. ${fresh.last_msg}" }
}

## After the match: the next level, blinds up, same table and mode.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        { ..model, last_msg: "ERROR: hand_in_progress finish the match or restart" }
    } else {
        level = if model.level >= 99 { 99 } else { model.level + 1 }
        viewer = if model.cpu and model.viewer != "spectator" { seat_name(model.human) } else { model.viewer }
        fresh = new_match(derived_seed(model), model.players, model.start_stack, viewer, model.cpu, model.human, level)
        { ..fresh, last_msg: "LEVEL ${U64.to_str(level)} blinds ${U64.to_str(sb_for_level(level))}/${U64.to_str(bb_for_level(level))}. ${fresh.last_msg}" }
    }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = RocText.digits_u64_or(arg(args, 0), 12, 0)
    players = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { model.players }
    stack = if List.len(args) >= 3 { RocText.digits_u64_or(arg(args, 2), 12, 0) } else { model.start_stack }
    mode = arg(args, 3)
    if seed == 0 {
        handle_restart(model)
    } else if players < 2 or players > 6 {
        { ..model, last_msg: "ERROR: invalid_players" }
    } else if stack < 100 or stack > 100000 {
        { ..model, last_msg: "ERROR: invalid_stack" }
    } else if mode != "" and mode != "solo" and mode != "hotseat" {
        { ..model, last_msg: "ERROR: invalid_mode solo or hotseat" }
    } else {
        cpu = if mode == "solo" { Bool.True } else if mode == "hotseat" { Bool.False } else { model.cpu }
        human = if model.human < players { model.human } else { 0 }
        viewer = if model.viewer == "spectator" {
            "spectator"
        } else if cpu {
            seat_name(human)
        } else if seat_index(model.viewer) < players {
            model.viewer
        } else {
            "p1"
        }
        fresh = new_match(norm_seed(seed), players, stack, viewer, cpu, human, 1)
        { ..fresh, last_msg: "NEW match players=${U64.to_str(players)} stack=${U64.to_str(stack)} ${if cpu { "solo" } else { "hotseat" }} ${fresh.last_msg}" }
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
    } else if action == "bet" and (amount == 0 or amount > stack or (amount < bb_of(model) and amount < stack)) {
        "invalid_bet min ${U64.to_str(bb_of(model))} max ${U64.to_str(stack)}"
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
    } else if model.cpu and seat != model.human {
        { ..model, last_msg: "ERROR: cpu_hand_hidden you are ${seat_name(model.human)}" }
    } else if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else {
        outcome = act_seat(model, seat, action, amount)
        if model.cpu and !Str.starts_with(outcome.last_msg, "ERROR") {
            cpu_loop(outcome, 600, note_of(outcome))
        } else {
            outcome
        }
    }
}

## One seat's checked action through the same handlers for human and CPU.
act_seat : Model, U64, Str, U64 -> Model
act_seat = |model, seat, action, amount| {
    problem = refusal(model, seat, action, amount)
    if problem != "" {
        { ..model, last_msg: "ERROR: ${problem}" }
    } else {
        outcome = apply(model, seat, action, amount)
        settle({ ..outcome.model, acted: RocList.replace_at(outcome.model.acted, seat, Bool.True), last_msg: "${shout(action)} ${seat_name(seat)}${outcome.note}" }, seat)
    }
}

## A hand or match result worth keeping in front of the CPU's reply.
note_of : Model -> Str
note_of = |model| if Str.contains(model.last_msg, "commitment") { model.last_msg } else { "" }

## CPU seats act until the human is on turn or the match ends. The fuel
## bound only guards a pathological raise war; stacks and the minimum
## raise bound every real exchange well below it.
cpu_loop : Model, U64, Str -> Model
cpu_loop = |model, fuel, note| {
    if !model.cpu or model.phase == "over" or fuel == 0 or model.turn == model.human or !can_act(model, model.turn) {
        if note != "" and note != model.last_msg and model.cpu and model.phase != "over" and model.turn == model.human and can_act(model, model.human) {
            { ..model, last_msg: "${note} ${model.last_msg} Your turn: ${options(model, model.human)}." }
        } else if note != "" and note != model.last_msg {
            { ..model, last_msg: "${note} ${model.last_msg}" }
        } else if model.cpu and model.phase != "over" and model.turn == model.human and can_act(model, model.human) and !Str.contains(model.last_msg, "Your turn") {
            { ..model, last_msg: "${model.last_msg} Your turn: ${options(model, model.human)}." }
        } else {
            model
        }
    } else {
        choice = cpu_choice(model, model.turn)
        moved = act_seat(model, model.turn, choice.action, choice.amount)
        safe = if Str.starts_with(moved.last_msg, "ERROR") {
            fallback = if model.current_bet > at(model.bets, model.turn) { "call" } else { "check" }
            act_seat(model, model.turn, fallback, 0)
        } else {
            moved
        }
        kept = if Str.contains(safe.last_msg, "commitment") { safe.last_msg } else { note }
        cpu_loop(safe, fuel - 1, kept)
    }
}

## What a CPU seat does, from its own hole cards, the board and the public
## betting only. Deterministic: the small jitter comes from public facts
## (seed, hand, seat, street, pot), never from a hidden card.
cpu_choice : Model, U64 -> { action : Str, amount : U64 }
cpu_choice = |model, seat| {
    owed = model.current_bet - at(model.bets, seat)
    stack = at(model.stacks, seat)
    pot_now = pot(model)
    jitter = (model.seed + model.hand_no * 31 + seat * 17 + street_index(model.phase) * 13 + pot_now) % 11
    raw = strength(model, seat) + jitter
    score = if raw > 104 { 99 } else if raw < 5 { 0 } else { raw - 5 }
    if owed == 0 {
        if score >= 68 or (score >= 45 and jitter >= 9) or (score < 35 and jitter == 0 and pot_now >= bb_of(model) * 4) {
            size = clamp_u64(pot_now / 2, bb_of(model), stack)
            if size >= stack { { action: "allin", amount: 0 } } else { { action: "bet", amount: size } }
        } else {
            { action: "check", amount: 0 }
        }
    } else if owed >= stack {
        if score >= 62 { { action: "call", amount: 0 } } else { { action: "fold", amount: 0 } }
    } else if stack <= bb_of(model) * 8 and score >= 70 {
        { action: "allin", amount: 0 }
    } else if score >= 86 and may_raise(model, seat) {
        target = model.current_bet + clamp_u64(pot_now / 2, model.min_raise, stack)
        if target >= at(model.bets, seat) + stack { { action: "allin", amount: 0 } } else { { action: "raise", amount: target } }
    } else {
        need = 24 + owed * 45 / (pot_now + owed)
        if score >= need or (owed <= bb_of(model) and score >= 32) {
            { action: "call", amount: 0 }
        } else {
            { action: "fold", amount: 0 }
        }
    }
}

## Hand strength 0 to 99 from a seat's own cards and the board: hole-card
## quality before the flop, made-hand category after it, a bonus when the
## hole cards actually contribute, and a flush draw. Used for the CPU and
## for the human's hint, so both read the same honest gauge.
strength : Model, U64 -> U64
strength = |model, seat| {
    mine = hole(model, seat)
    cards = board(model)
    if List.is_empty(cards) {
        r_hi = max_u64(rank(List.first(mine) ?? 0), rank(List.get(mine, 1) ?? 0))
        r_lo = min_u64(rank(List.first(mine) ?? 0), rank(List.get(mine, 1) ?? 0))
        pair = if r_hi == r_lo { 35 } else { 0 }
        suited = if suit(List.first(mine) ?? 0) == suit(List.get(mine, 1) ?? 0) { 6 } else { 0 }
        connected = if r_hi - r_lo == 1 { 4 } else { 0 }
        min_u64(r_hi * 3 + r_lo * 2 + pair + suited + connected, 99)
    } else {
        category = best_score(List.concat(mine, cards)) / category_base
        base = at([18, 38, 55, 68, 76, 82, 88, 94, 99], category)
        hole_pair = if rank(List.first(mine) ?? 0) == rank(List.get(mine, 1) ?? 0) { 6 } else { 0 }
        matches = if List.any(mine, |c| List.any(cards, |b| rank(b) == rank(c))) { 4 } else { 0 }
        suited_count = List.fold(RocList.indices(4), 0, |best, st| max_u64(best, List.count_if(List.concat(mine, cards), |c| suit(c) == st)))
        draw = if suited_count == 4 and List.len(cards) < 5 { 10 } else { 0 }
        min_u64(base + hole_pair + matches + draw, 99)
    }
}

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a > b { a } else { b }

## Carry out a checked action and log it.
apply : Model, U64, Str, U64 -> { model : Model, note : Str }
apply = |model, seat, action, amount| {
    stack = at(model.stacks, seat)
    owed = model.current_bet - at(model.bets, seat)
    if action == "fold" {
        { model: log({ ..model, folded: RocList.replace_at(model.folded, seat, Bool.True) }, "${seat_name(seat)} folds"), note: "" }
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
    paid = log({ ..model, stacks: RocList.replace_at(model.stacks, s, at(model.stacks, s) + amount) }, "${seat_name(s)} wins ${U64.to_str(amount)} uncontested")
    end_hand(paid, "${seat_name(s)} wins ${U64.to_str(amount)}", [s])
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
award : Model, List(Layer), List(U64) -> { stacks : List(U64), lines : List(Str), winners : List(U64) }
award = |model, pots, scores| {
    contenders = List.keep_if(seats(model), |s| contending(model, s))
    List.fold(pots, { stacks: model.stacks, lines: [], winners: [] }, |acc, layer| {
        eligible = if List.is_empty(layer.eligible) { contenders } else { layer.eligible }
        best = List.fold(eligible, 0, |b, s| if at(scores, s) > b { at(scores, s) } else { b })
        winners = List.keep_if(from_button(model), |s| holds(eligible, s) and at(scores, s) == best)
        count = List.len(winners)
        share = if count == 0 { 0 } else { layer.amount / count }
        extra = if count == 0 { 0 } else { layer.amount - share * count }
        first = List.first(winners) ?? 0
        stacks = List.fold(winners, acc.stacks, |st, s| {
            bonus = if s == first { extra } else { 0 }
            RocList.replace_at(st, s, at(st, s) + share + bonus)
        })
        names = Str.join_with(List.map(winners, seat_name), ",")
        fresh_winners = List.fold(winners, acc.winners, |ws, s| if holds(ws, s) { ws } else { List.append(ws, s) })
        { stacks: stacks, lines: List.append(acc.lines, "${names} wins ${U64.to_str(layer.amount)}"), winners: fresh_winners }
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
    end_hand(paid, Str.join_with(result.lines, "; "), result.winners)
}

## Reveal the deck, then deal the next hand or end the match. In solo a
## busted human ends the match at once, with the chip leader named, rather
## than watching the CPU seats play it out.
end_hand : Model, Str, List(U64) -> Model
end_hand = |model, summary, winners| {
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    cleared = {
        ..model,
        bets: List.map(seats(model), |_| 0),
        contrib: List.map(seats(model), |_| 0),
        current_bet: 0,
        wins: List.fold(winners, model.wins, |ws, s| RocList.replace_at(ws, s, at(ws, s) + 1)),
    }
    revealed = log(cleared, "hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}")
    stacks_text = Str.join_with(List.map(seats(model), |s| "${seat_name(s)}=${U64.to_str(at(model.stacks, s))}"), " ")
    logged = log(revealed, "hand ${hand} stacks ${stacks_text}")
    alive = List.keep_if(seats(model), |s| at(model.stacks, s) > 0)
    if List.len(alive) <= 1 {
        champion = List.first(alive) ?? 0
        final = log({ ..logged, phase: "over", winner: champion, in_hand: List.map(seats(model), |_| Bool.False) }, "match over, ${seat_name(champion)} won")
        banner = if model.cpu and champion == model.human {
            "WINNER you (${seat_name(champion)}) take every chip at level ${U64.to_str(model.level)}. ${summary}. commitment ${check}. Type next for level ${U64.to_str(model.level + 1)} with bigger blinds, or restart."
        } else if model.cpu {
            "GAME OVER ${seat_name(champion)} takes every chip at level ${U64.to_str(model.level)}. ${summary}. commitment ${check}. Type next for level ${U64.to_str(model.level + 1)}, or restart to try again."
        } else {
            "OVER ${seat_name(champion)} won. ${summary}. commitment ${check}. Type next for level ${U64.to_str(model.level + 1)} with bigger blinds, or restart."
        }
        { ..final, last_msg: banner }
    } else if model.cpu and at(model.stacks, model.human) == 0 {
        leader = leader_seat(logged)
        final = log({ ..logged, phase: "over", winner: leader, in_hand: List.map(seats(model), |_| Bool.False) }, "match over, ${seat_name(model.human)} out, leader ${seat_name(leader)}")
        { ..final, last_msg: "GAME OVER you are out of chips at level ${U64.to_str(model.level)}; ${seat_name(leader)} leads with ${U64.to_str(at(model.stacks, leader))}. ${summary}. commitment ${check}. Type next for level ${U64.to_str(model.level + 1)}, or restart to try again." }
    } else {
        next = deal(logged)
        { ..next, last_msg: "HAND ${hand} ${summary}. commitment ${check}. ${next.last_msg}" }
    }
}

## Chips a seat owns, stack plus what it has put in this hand.
chips_of : Model, U64 -> U64
chips_of = |model, s| at(model.stacks, s) + at(model.contrib, s)

## The seat holding the most chips, first such seat on a tie.
leader_seat : Model -> U64
leader_seat = |model| List.fold(seats(model), 0, |best, s| if chips_of(model, s) > chips_of(model, best) { s } else { best })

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
    counts = List.map(RocList.indices(13), |r| List.count_if(five, |c| rank(c) == r))
    high_first = List.map(RocList.indices(13), |i| 12 - i)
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
    padded = List.concat(breakers, List.map(RocList.indices(5 - List.len(breakers)), |_| 0))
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
    who = if model.cpu and s == model.human { " (you)" } else if model.cpu { " (CPU)" } else { "" }
    "${seat_name(s)}${button}${who}: stack ${U64.to_str(at(model.stacks, s))} bet ${U64.to_str(at(model.bets, s))}${state} hands won ${U64.to_str(at(model.wins, s))}"
}

## A seat that has acted may raise again only after a full raise, which
## clears its `acted` flag; a short all-in leaves the flag set.
may_raise : Model, U64 -> Bool
may_raise = |model, seat| model.current_bet == 0 or !flag(model.acted, seat)

## The bet to match: preflop it is never below the big blind, even when the
## big blind posted short.
bring_in : Str, List(U64), U64 -> U64
bring_in = |phase, bets, bb| {
    top = List.fold(bets, 0, |acc, b| if b > acc { b } else { acc })
    if phase == "preflop" and top > 0 and top < bb { bb } else { top }
}

## What `seat` may do on its turn.
options : Model, U64 -> Str
options = |model, s| {
    owed = model.current_bet - at(model.bets, s)
    stack = at(model.stacks, s)
    main = if owed == 0 { "check" } else { "call ${U64.to_str(if owed > stack { stack } else { owed })}" }
    more = if stack <= owed or !may_raise(model, s) {
        ""
    } else if model.current_bet == 0 and stack <= bb_of(model) {
        " | bet ${U64.to_str(stack)}"
    } else if model.current_bet == 0 {
        " | bet ${U64.to_str(bb_of(model))}-${U64.to_str(stack)}"
    } else {
        " | raise ${U64.to_str(min_u64(model.current_bet + model.min_raise, at(model.bets, s) + stack))}-${U64.to_str(at(model.bets, s) + stack)}"
    }
    shove = if stack > owed and !may_raise(model, s) { "" } else { " | allin" }
    "fold | ${main}${more}${shove}"
}

strength_word : U64 -> Str
strength_word = |score| if score >= 85 { "premium" } else if score >= 65 { "strong" } else if score >= 45 { "medium" } else { "weak" }

## Guidance from the viewer's own cards and public facts only: hand
## strength and the pot odds a call is getting.
hint_line : Model, U64 -> Str
hint_line = |model, idx| {
    score = strength(model, idx)
    owed = model.current_bet - at(model.bets, idx)
    if owed > 0 {
        need = owed * 100 / (pot(model) + owed)
        "hint: ${strength_word(score)} hand (${U64.to_str(score)}/100), pot odds: call ${U64.to_str(owed)} into ${U64.to_str(pot(model))} needs about ${U64.to_str(need)}% to break even"
    } else {
        "hint: ${strength_word(score)} hand (${U64.to_str(score)}/100), no bet to call; bare bet bets half the pot"
    }
}

## Danger the viewer should see before acting, or "".
warning_line : Model, U64 -> Str
warning_line = |model, idx| {
    owed = model.current_bet - at(model.bets, idx)
    stack = at(model.stacks, idx)
    facing_allin = owed > 0 and List.any(seats(model), |s| s != idx and contending(model, s) and flag(model.allin, s))
    parts = List.concat(
        if facing_allin { ["facing an all-in"] } else { [] },
        List.concat(
            if owed > 0 and owed >= stack { ["a call puts you all in"] } else { [] },
            if stack > 0 and stack < bb_of(model) * 10 and contending(model, idx) and !flag(model.allin, idx) { ["short stack ${U64.to_str(stack)}, under 10 big blinds"] } else { [] },
        ),
    )
    if List.is_empty(parts) { "" } else { "WARNING: ${Str.join_with(parts, "; ")}" }
}

## The button row the host deck, text box and terminal can all drive.
## Every label is a complete canonical command.
button_row : Model, Str -> Str
button_row = |model, viewer| {
    idx = seat_index(viewer)
    if model.phase == "over" {
        "[next] [restart] [solo] [hotseat] [help]"
    } else if model.cpu and idx != model.human {
        "[as ${seat_name(model.human)}] [restart] [help]"
    } else if model.turn == idx and can_act(model, idx) {
        if model.current_bet > at(model.bets, idx) { "[call] [raise] [allin] [fold] [help]" } else { "[check] [bet] [allin] [fold] [help]" }
    } else if !model.cpu {
        "[as ${seat_name(model.turn)}] [solo] [restart] [help]"
    } else {
        "[restart] [help]"
    }
}

goal_line : Model -> Str
goal_line = |model| {
    mode = if model.cpu { "solo, you are ${seat_name(model.human)} vs CPU" } else { "hotseat, pass and play (solo for CPU opponents)" }
    "goal: take every chip to win the match; level ${U64.to_str(model.level)} blinds ${U64.to_str(sb_of(model))}/${U64.to_str(bb_of(model))}; ${mode}"
}

leader_line : Model -> Str
leader_line = |model| {
    leader = leader_seat(model)
    base = "leader: ${seat_name(leader)} ${U64.to_str(chips_of(model, leader))} chips"
    if model.cpu {
        rank = 1 + List.count_if(seats(model), |s| chips_of(model, s) > chips_of(model, model.human))
        "${base} | you ${seat_name(model.human)} ${U64.to_str(chips_of(model, model.human))} chips, rank ${U64.to_str(rank)} of ${U64.to_str(model.players)}, hands won ${U64.to_str(at(model.wins, model.human))}"
    } else {
        base
    }
}

## The lines one viewer may see: only that seat's hole cards, and in solo
## only the human seat's, whoever asks.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    hidden = model.cpu and idx != model.human
    cards = board(model)
    board_text = if List.is_empty(cards) { "(none)" } else { deck_text(cards) }
    public = List.concat(
        [goal_line(model), leader_line(model), "board: ${board_text}", "pot: ${U64.to_str(pot(model))}"],
        List.concat(List.map(seats(model), |s| seat_line(model, s)), [button_row(model, viewer)]),
    )
    if idx >= model.players or hidden or !flag(model.in_hand, idx) {
        public
    } else {
        mine = hole(model, idx)
        made = if List.len(cards) >= 3 { ", ${hand_name(best_score(List.concat(mine, cards)))}" } else { "" }
        own = ["your cards: ${deck_text(mine)}${made}"]
        prompt = if model.turn == idx and can_act(model, idx) and model.phase != "over" { ["your turn: ${options(model, idx)}", hint_line(model, idx)] } else { [] }
        warning = warning_line(model, idx)
        alerts = if warning == "" or model.phase == "over" { [] } else { [warning] }
        List.concat(List.concat(List.concat(own, prompt), alerts), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "winner=${seat_name(model.winner)}" } else { "turn=${seat_name(model.turn)} to_call=${U64.to_str(model.current_bet)}" }
    mode = if model.cpu { "solo" } else { "hotseat" }
    "HOLDEM viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} pot=${U64.to_str(pot(model))} blinds=${U64.to_str(sb_of(model))}/${U64.to_str(bb_of(model))} level=${U64.to_str(model.level)} mode=${mode} leader=${seat_name(leader_seat(model))}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title: "Texas Hold'em", app_id: "holdem", viewer: model.viewer, message: model.last_msg, table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records carry only public facts: stacks, bets, the board, the pot, the
## commitment and the journal, whose reveal comes after the hand ends.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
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
    { key: "mode", value: RocJson.String(if model.cpu { "solo" } else { "hotseat" }) },
    { key: "level", value: num(model.level) },
    { key: "blinds", value: RocJson.String("${U64.to_str(sb_of(model))}/${U64.to_str(bb_of(model))}") },
    { key: "human", value: RocJson.String(seat_name(model.human)) },
    { key: "leader", value: RocJson.String(seat_name(leader_seat(model))) },
    { key: "wins", value: RocJson.Array(List.map(model.wins, num)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("holdem") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seats(model), |s| RocJson.String(seat_name(s)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { seat_name(model.winner) } else { "in_progress" }) },
            { key: "level", value: num(model.level) },
            { key: "mode", value: RocJson.String(if model.cpu { "solo" } else { "hotseat" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

flags_text : List(Bool) -> Str
flags_text = |flags| Str.join_with(List.map(flags, |b| if b { "1" } else { "0" }), "")

parse_flags : Str -> List(Bool)
parse_flags = |text| List.map(Str.to_utf8(text), |b| b == 49)

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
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
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "cpu", value: num(if model.cpu { 1 } else { 0 }) },
    { key: "human", value: num(model.human) },
    { key: "level", value: num(model.level) },
    { key: "wins", value: RocJson.Array(List.map(model.wins, num)) },
]), "{}")

## A restore rebuilds the deck and its commitment from the seed and hand
## number, so hole cards are always the dealer's own, and refuses a
## snapshot whose chips do not add up to the starting stacks.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "HOLDEM1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            players = RocJson.get_u64_or(obj, "players", 0)
            start_stack = RocJson.get_u64_or(obj, "start_stack", 0)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            phase = RocJson.get_string_or(obj, "phase", "")
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            stacks = List.map(RocJson.get_array_or(obj, "stacks", []), json_num)
            bets = List.map(RocJson.get_array_or(obj, "bets", []), json_num)
            contrib = List.map(RocJson.get_array_or(obj, "contrib", []), json_num)
            in_hand = parse_flags(RocJson.get_string_or(obj, "in_hand", ""))
            folded = parse_flags(RocJson.get_string_or(obj, "folded", ""))
            allin = parse_flags(RocJson.get_string_or(obj, "allin", ""))
            acted = parse_flags(RocJson.get_string_or(obj, "acted", ""))
            header_ok = seed > 0 and seed < 1000000007 and players >= 2 and players <= 6 and start_stack >= 100 and start_stack <= 100000 and hand_no >= 1 and hand_no <= 100000
            phase_ok = List.any(["preflop", "flop", "turn", "river", "over"], |p| p == phase)
            shape_ok = List.all([List.len(stacks), List.len(bets), List.len(contrib), List.len(in_hand), List.len(folded), List.len(allin), List.len(acted)], |n| n == players)
            if !header_ok or !phase_ok or !shape_ok {
                init(0)
            } else if total(stacks) + total(contrib) != players * start_stack or !List.all(RocList.indices(players), |s| at(bets, s) <= at(contrib, s)) {
                init(0)
            } else {
                saved_raise = RocJson.get_u64_or(obj, "min_raise", 0)
                # Additive solo fields: a legacy snapshot without them was a
                # hotseat match at level 1, and restores as exactly that.
                cpu = RocJson.get_u64_or(obj, "cpu", 0) == 1
                human = RocJson.get_u64_or(obj, "human", 0) % players
                saved_level = RocJson.get_u64_or(obj, "level", 1)
                level = if saved_level == 0 { 1 } else if saved_level > 99 { 99 } else { saved_level }
                saved_wins = List.map(RocJson.get_array_or(obj, "wins", []), json_num)
                wins = if List.len(saved_wins) == players { List.map(saved_wins, |w| min_u64(w, 100000)) } else { List.map(RocList.indices(players), |_| 0) }
                deck = shuffled(seed, hand_no)
                base = new_match(seed, players, start_stack, "p1", Bool.False, human, level)
                {
                    ..base,
                    hand_no: hand_no,
                    button: RocJson.get_u64_or(obj, "button", 0) % players,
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
                    turn: RocJson.get_u64_or(obj, "turn", 0) % players,
                    current_bet: bring_in(phase, bets, bb_for_level(level)),
                    min_raise: if saved_raise < bb_for_level(level) or saved_raise > players * start_stack { bb_for_level(level) } else { saved_raise },
                    winner: RocJson.get_u64_or(obj, "winner", 99),
                    viewer: if viewer == "spectator" {
                        "spectator"
                    } else if cpu {
                        seat_name(human)
                    } else if seat_index(viewer) < players {
                        viewer
                    } else {
                        "p1"
                    },
                    journal: Panel.journal_read(obj, max_journal),
                    steps: RocJson.get_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY holdem")),
                    cpu: cpu,
                    human: human,
                    level: level,
                    wins: wins,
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
sort_cards = |cards| List.keep_if(RocList.indices(52), |c| holds(cards, c))

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if holds(acc, c) { acc } else { List.append(acc, c) }))

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(RocList.indices(List.len(seat_names)), 99, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

list_at : List(List(U64)), U64 -> List(U64)
list_at = |lists, idx| List.get(lists, idx) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 0)
    Err(_) => 0
}

# --- SHA-256 ---------------------------------------------------------------

mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.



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
    List.fold(RocList.indices(40), model, |m, _| if m.hand_no == start and m.phase != "over" { passive(m, 1) } else { m })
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

## A hotseat match at the default table, for the pass-and-play mechanics.
hot : U64 -> Model
hot = |seed| new_match(norm_seed(seed), default_players, default_stack, "p1", Bool.False, 0, 1)

## Solo: the human calls or checks, the CPU seats answer inside update,
## until the hand number changes or the match ends.
play_solo_hand : Model -> Model
play_solo_hand = |model| {
    start = model.hand_no
    List.fold(RocList.indices(60), model, |m, _| {
        if m.hand_no == start and m.phase != "over" and m.turn == m.human {
            word = if m.current_bet > at(m.bets, m.human) { "call" } else { "check" }
            run(m, [word])
        } else {
            m
        }
    })
}

## Solo: the human shoves or calls until the match ends.
solo_shove : Model, U64 -> Model
solo_shove = |model, count| {
    if count == 0 or model.phase == "over" or model.turn != model.human {
        model
    } else {
        word = if model.current_bet > at(model.bets, model.human) { "call" } else { "allin" }
        solo_shove(run(model, [word]), count - 1)
    }
}

expect Sha256.hash_bytes(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)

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
    List.all(RocList.indices(8), |i| at(scores, i) < at(scores, i + 1))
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
    m = hot(7)
    List.len(m.deck) == 52
    and distinct(m.deck) == 52
    and m.commit == commitment(1, m.deck)
    and m.button == 0
    and m.bets == [0, 10, 20, 0]
    and m.turn == 3
    and m.current_bet == 20
    and chips(m) == 4000
    and snapshot(hot(7)) == snapshot(m)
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
    m = hot(7)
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
    m = run(hot(7), ["as p4", "raise 60"])
    m.current_bet == 60 and m.min_raise == 40 and m.turn == 0
    and run(m, ["as p1", "raise 90"]).last_msg == "ERROR: raise_too_small min 100"
}

# A hand checked down to the showdown reveals the deck against its
# commitment, keeps every chip, and deals the next hand with the button moved.
expect {
    m = play_hand(hot(7))
    m.hand_no == 2
    and chips(m) == 4000
    and m.button == 1
    and List.any(m.journal, |l| Str.contains(l, "hand 1 reveal deck") and Str.contains(l, "commitment ok"))
    and List.any(m.journal, |l| Str.contains(l, "shows"))
}

# The board grows street by street, and a seat sees its made hand.
expect {
    m = run(hot(7), ["as p4", "call", "as p1", "call", "as p2", "call", "as p3", "check"])
    m.phase == "flop"
    and List.len(board(m)) == 3
    and m.turn == 1
    and List.any(projection(m, "p2"), |l| Str.starts_with(l, "your cards") and Str.contains(l, ", "))
}

# Everyone folds to the big blind, who takes the blinds without showing.
expect {
    m = run(hot(7), ["as p4", "fold", "as p1", "fold", "as p2", "fold"])
    m.hand_no == 2
    and at(m.stacks, 2) + at(m.bets, 2) == 1010
    and at(m.stacks, 1) == 990
    and chips(m) == 4000
    and !List.any(m.journal, |l| Str.contains(l, "shows"))
}

# Side pots: an all-in seat wins only what every seat matched.
expect {
    base = { ..hot(7), stacks: [0, 0, 0, 0], contrib: [100, 300, 300, 0], in_hand: [Bool.True, Bool.True, Bool.True, Bool.False], folded: [Bool.False, Bool.False, Bool.False, Bool.False] }
    pots = layers(base)
    List.map(pots, |p| p.amount) == [300, 400]
    and award(base, pots, [5, 3, 4, 0]).stacks == [300, 0, 400, 0]
}

# A split pot gives the odd chip to the first winner left of the button, and
# a folded seat's chips stay in the pot.
expect {
    base = { ..hot(7), stacks: [0, 0, 0, 0], contrib: [100, 100, 100, 1], in_hand: [Bool.True, Bool.True, Bool.True, Bool.True], folded: [Bool.False, Bool.False, Bool.False, Bool.True] }
    award(base, layers(base), [5, 5, 4, 0]).stacks == [150, 151, 0, 0]
}

# Snapshots round-trip, rebuild the same deck, and refuse chips that do not
# add up.
expect {
    m = run(hot(7), ["as p4", "raise 60", "as p1", "call"])
    back = restore(snapshot(m))
    snapshot(back) == snapshot(m)
    and back.deck == m.deck
    and restore(snapshot({ ..m, stacks: RocList.replace_at(m.stacks, 0, 5000) })).seed == 1
    and restore("junk").seed == 1
}

# All in every hand until one seat holds every chip.
expect {
    m = shove(run(hot(7), ["new 3 2 100"]), 400)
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
    and run(hot(7), ["as p4", "new 7 2 100"]).viewer == "p1"
}

# A short all-in does not reopen raising for a seat that already acted, but
# that seat may still call.
expect {
    start = hot(7)
    m = run({ ..start, stacks: RocList.replace_at(start.stacks, 0, 80) }, ["as p4", "raise 60", "as p1", "allin", "as p2", "call", "as p3", "call"])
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
    start = hot(7)
    flop = { ..start, phase: "flop", current_bet: 0, bets: [0, 0, 0, 0], acted: [Bool.False, Bool.False, Bool.False, Bool.False], stacks: RocList.replace_at(start.stacks, 0, 15) }
    bring_in("preflop", [10, 15, 0, 0], 20) == 20
    and bring_in("preflop", [10, 20, 60, 0], 20) == 60
    and bring_in("flop", [0, 15, 0, 0], 20) == 15
    and options(flop, 0) == "fold | check | bet 15 | allin"
}

# A restore keeps a saved minimum raise that the table's chips can cover.
expect {
    m = hot(7)
    restore(snapshot({ ..m, min_raise: 3000 })).min_raise == 3000
    and restore(snapshot({ ..m, min_raise: 5000 })).min_raise == 20
}

# Solo is the default: the CPU seat before the human has already acted,
# the human is on turn with a button row, goal and leader in view, and a
# CPU hand can neither be viewed nor played by the human.
expect {
    m = init(7)
    m.cpu
    and m.human == 0
    and m.turn == 0
    and m.level == 1
    and chips(m) == 4000
    and Str.contains(view(m), "[call]")
    and List.any(projection(m, "p1"), |l| Str.starts_with(l, "goal: take every chip"))
    and List.any(projection(m, "p1"), |l| Str.starts_with(l, "leader:"))
    and List.any(projection(m, "p1"), |l| Str.contains(l, "(CPU)"))
    and List.any(projection(m, "p1"), |l| Str.starts_with(l, "hint:") and Str.contains(l, "pot odds"))
    and run(m, ["as p2"]).last_msg == "ERROR: cpu_hand_hidden you are p1"
    and !List.any(projection(m, "p2"), |l| Str.starts_with(l, "your cards"))
    and snapshot(init(7)) == snapshot(m)
}

# A full solo hand against the CPU: the human only calls or checks, every
# chip is accounted for, hands won are recorded, and the next hand deals.
expect {
    m = play_solo_hand(init(7))
    (m.hand_no >= 2 or m.phase == "over")
    and chips(m) == 4000
    and total(m.wins) >= 1
    and List.any(m.journal, |l| Str.contains(l, "hand 1 reveal deck") and Str.contains(l, "commitment ok"))
    and Str.contains(records(m), "\"leader\"")
    and Str.contains(records(m), "\"mode\"")
    and Str.contains(records(m), "\"solo\"")
}

# A whole solo match to completion, then next climbs a level with bigger
# blinds and restart keeps the setup and level.
expect {
    m = solo_shove(run(init(7), ["new 3 2 100"]), 400)
    after = run(m, ["next"])
    again = run(after, ["restart"])
    m.phase == "over"
    and chips(m) == 200
    and (Str.contains(m.last_msg, "WINNER") or Str.contains(m.last_msg, "GAME OVER"))
    and Str.contains(view(m), "[next]")
    and after.level == 2
    and after.cpu
    and after.players == 2
    and after.start_stack == 100
    and after.hand_no == 1
    and Str.contains(status_line(after), "blinds=20/40")
    and again.level == 2
    and again.players == 2
    and again.start_stack == 100
    and again.cpu
    and again.hand_no == 1
}

# Aliases and bare amounts canonicalise to the tape commands: a shouted
# call, a bare minimum raise, a shove, and a bare half-pot bet in hotseat.
expect {
    called = run(init(7), ["CALL"])
    raised = run(init(7), ["raise"])
    shoved = run(init(7), ["shove"])
    flop = run(hot(7), ["as p4", "call", "as p1", "call", "as p2", "call", "as p3", "check", "as p2", "bet"])
    List.any(called.journal, |l| Str.contains(l, "p1 calls"))
    and List.any(raised.journal, |l| Str.contains(l, "p1 raises to"))
    and List.any(shoved.journal, |l| Str.contains(l, "p1 goes all in"))
    and flop.phase == "flop"
    and flop.current_bet == 40
    and canonical("Shove") == "allin"
    and canonical("Next") == "next"
}

# The CPU reads only its own cards: aces do not fold to a big bet, seven
# two does, and swapping an opponent's hidden cards changes nothing.
expect {
    base = hot(7)
    facing = { ..base, current_bet: 500, bets: [0, 10, 20, 0], contrib: [500, 10, 20, 0] }
    aces = { ..facing, deck: RocList.replace_at(RocList.replace_at(base.deck, 2, 12), 3, 25) }
    weak = { ..facing, deck: RocList.replace_at(RocList.replace_at(base.deck, 2, 0), 3, 18) }
    swapped = { ..weak, deck: RocList.replace_at(RocList.replace_at(weak.deck, 0, 12), 1, 25) }
    cpu_choice(aces, 1).action != "fold"
    and cpu_choice(weak, 1).action == "fold"
    and cpu_choice(swapped, 1).action == cpu_choice(weak, 1).action
}

# Danger is named before the human acts: facing an all-in with a short
# stack warns, and the hint prices the call.
expect {
    m = { ..init(7), current_bet: 500, bets: [0, 500, 20, 0], contrib: [0, 500, 20, 0], allin: [Bool.False, Bool.True, Bool.False, Bool.False], stacks: [150, 490, 980, 1000] }
    List.any(projection(m, "p1"), |l| Str.starts_with(l, "WARNING:") and Str.contains(l, "facing an all-in"))
    and List.any(projection(m, "p1"), |l| Str.starts_with(l, "WARNING:") and Str.contains(l, "short stack"))
    and List.any(projection(m, "p1"), |l| Str.starts_with(l, "hint:") and Str.contains(l, "pot odds"))
}

# Solo snapshots round-trip the new state, and a legacy snapshot with no
# solo fields still restores as the hotseat match it was saved from.
expect {
    m = play_solo_hand(init(7))
    back = restore(snapshot(m))
    legacy = restore("{\"v\":\"HOLDEM1\",\"seed\":7,\"players\":4,\"start_stack\":1000,\"hand_no\":1,\"button\":0,\"stacks\":[1000,990,980,1000],\"bets\":[0,10,20,0],\"contrib\":[0,10,20,0],\"in_hand\":\"1111\",\"folded\":\"0000\",\"allin\":\"0000\",\"acted\":\"0000\",\"phase\":\"preflop\",\"turn\":3,\"current_bet\":20,\"min_raise\":20,\"winner\":99,\"viewer\":\"p4\",\"journal\":[],\"steps\":0,\"last_msg\":\"DEAL\"}")
    snapshot(back) == snapshot(m)
    and back.cpu == m.cpu
    and back.human == m.human
    and back.level == m.level
    and back.wins == m.wins
    and !legacy.cpu
    and legacy.level == 1
    and legacy.turn == 3
    and legacy.viewer == "p4"
    and chips(legacy) == 4000
    and legacy.wins == [0, 0, 0, 0]
}

# Mode switches keep the table: hotseat hands every seat back, solo takes
# the human seat again, and next refuses to skip a live match.
expect {
    table = run(init(7), ["hotseat"])
    back = run(table, ["solo"])
    !table.cpu
    and table.players == 4
    and back.cpu
    and back.human == 0
    and back.turn == 0
    and run(init(7), ["next"]).last_msg == "ERROR: hand_in_progress finish the match or restart"
    and run(init(7), ["restart"]).hand_no == 1
}
