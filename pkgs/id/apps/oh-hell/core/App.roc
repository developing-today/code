import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import cards.Cards
import kit.Panel
import primitives.Cohort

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
    difficulty : Str,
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
    attempt : U64,
    debt : U64,
    hints : U64,
    forfeited : U64,
    human : U64,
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

## Seeds live in 1..1000000006, so wrapping never lands on the invalid 0
## that restore would refuse.
normalize_seed : U64 -> U64
normalize_seed = |seed| if seed == 0 { 1 } else { ((seed - 1) % 1000000006) + 1 }

init : U64 -> Model
init = |seed| new_match(normalize_seed(seed), default_seats, "p1")

## Debt is priced in grade points (multiples of 5, capped); attempt salts
## the deal so a reset/retry never replays an identical, peeked board.
## Attempt 0 with no debt is exactly the legacy game and snapshot.
max_debt : U64
max_debt = 9995

add_debt : U64, U64 -> U64
add_debt = |debt, penalty| if debt + penalty > max_debt { max_debt } else { debt + penalty }

next_attempt : U64 -> U64
next_attempt = |attempt| if attempt >= 9999 { attempt } else { attempt + 1 }

new_match : U64, U64, Str -> Model
new_match = |seed, seats, viewer| new_match_full(seed, seats, viewer, 0, 0)

new_match_full : U64, U64, Str, U64, U64 -> Model
new_match_full = |seed, seats, viewer, attempt, debt| {
    blank = {
        difficulty: "normal",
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
        attempt: attempt,
        debt: debt,
        hints: 0,
        forfeited: 0,
        human: if seat_index(viewer) < seats { seat_index(viewer) } else { max_seats },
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
shuffled : U64, U64, U64 -> List(U64)
shuffled = |seed, hand_no, attempt| {
    salted = seed + (attempt % 10000) * 10007
    Cards.draw_shuffle(Rng.step(salted * 2654435761 + hand_no * 40503 + 29)).deck
}

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| Blake3.hash_bytes(Str.to_utf8("oh-hell hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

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
    deck = shuffled(model.seed, hand_no, model.attempt)
    first = first_seat(hand_no, seats)
    dealt_count = seats * size
    hands = List.map(RocList.indices(seats), |s| sort_cards(List.map(List.keep_if(RocList.indices(dealt_count), |k| (first + k) % seats == s), |k| List.get(deck, k) ?? 0)))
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
    command = canonical(cmd.command)
    next = if command == "" {
        { ..model, last_msg: "ERROR: empty_command try help or [Help]" }
    } else if !args_ok(command, List.len(cmd.args)) {
        { ..model, last_msg: "ERROR: usage ${usage_for(command)}" }
    } else {
        match command {
            "as" => handle_as(model, arg(cmd.args, 0))
            "seats" => handle_seats(model, arg(cmd.args, 0))
            "bid" => handle_bid(model, arg(cmd.args, 0))
            "play" => handle_play(model, arg(cmd.args, 0))
            "new" => handle_new(model, arg(cmd.args, 0))
            "cpu" => handle_cpu(model)
            "hint" => handle_hint(model)
            "next" => handle_next(model)
            "reset" => handle_reset(model)
            "help" => { ..model, last_msg: help_text }
            "quit" => handle_quit(model)
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)} try help" }
        }
    }
    # Junk is a loud ERROR and changes nothing but the message: no step,
    # no state. Only accepted commands count as steps.
    if command == "" or Str.starts_with(next.last_msg, "ERROR") { { ..next, steps: model.steps } } else { { ..next, steps: next.steps + 1 } }
}

## Button labels, capitals, bracketed labels and one-letter keys all mean
## the same command, so a deck sending the label verbatim, a text box and a
## terminal all drive the game identically.
canonical : Str -> Str
canonical = |command| {
    if List.contains(["cpu", "Cpu", "CPU", "[cpu]", "[Cpu]", "[CPU]", "c", "C", "auto", "Auto", "AUTO"], command) {
        "cpu"
    } else if List.contains(["hint", "Hint", "HINT", "[hint]", "[Hint]", "[HINT]"], command) {
        "hint"
    } else if List.contains(["next", "Next", "NEXT", "[next]", "[Next]", "[NEXT]", "n", "N", "rematch", "Rematch", "REMATCH"], command) {
        "next"
    } else if List.contains(["reset", "Reset", "RESET", "[reset]", "[Reset]", "[RESET]", "r", "R", "restart", "Restart", "RESTART"], command) {
        "reset"
    } else if List.contains(["help", "Help", "HELP", "[help]", "[Help]", "[HELP]", "h", "H", "?"], command) {
        "help"
    } else if List.contains(["bid", "Bid", "BID", "[bid]", "[Bid]", "[BID]"], command) {
        "bid"
    } else if List.contains(["play", "Play", "PLAY", "[play]", "[Play]", "[PLAY]"], command) {
        "play"
    } else if List.contains(["as", "As", "AS", "[as]", "[As]", "[AS]", "viewer", "Viewer", "VIEWER"], command) {
        "as"
    } else if List.contains(["seats", "Seats", "SEATS", "[seats]", "[Seats]", "[SEATS]"], command) {
        "seats"
    } else if List.contains(["new", "New", "NEW", "[new]", "[New]", "[NEW]"], command) {
        "new"
    } else if List.contains(["quit", "Quit", "QUIT", "[quit]", "[Quit]", "[QUIT]", "exit", "Exit", "EXIT"], command) {
        "quit"
    } else {
        command
    }
}

## Commands taking one argument, and commands taking none. Anything else
## is refused with a usage line instead of silently ignoring the extras.
args_ok : Str, U64 -> Bool
args_ok = |command, argc| {
    if List.contains(["as", "seats", "bid", "play", "new"], command) {
        argc == 1
    } else if List.contains(["cpu", "hint", "next", "reset", "help", "quit"], command) {
        argc == 0
    } else {
        Bool.True
    }
}

usage_for : Str -> Str
usage_for = |command| match command {
    "as" => "as p1..p5|spectator"
    "seats" => "seats <3-5>"
    "bid" => "bid <0-hand size>"
    "play" => "play <card>"
    "new" => "new <seed>"
    _ => "${command} (no arguments)"
}

## Seat words in any case, plus spectator aliases.
seat_word : Str -> Str
seat_word = |word| {
    if word == "P1" {
        "p1"
    } else if word == "P2" {
        "p2"
    } else if word == "P3" {
        "p3"
    } else if word == "P4" {
        "p4"
    } else if word == "P5" {
        "p5"
    } else if List.contains(["Spectator", "SPECTATOR", "spec", "Spec", "SPEC", "watch", "Watch", "WATCH"], word) {
        "spectator"
    } else {
        word
    }
}

## Number words for bids and seat counts, in any common case.
number_text : Str -> Str
number_text = |word| {
    if List.contains(["zero", "Zero", "ZERO"], word) {
        "0"
    } else if List.contains(["one", "One", "ONE"], word) {
        "1"
    } else if List.contains(["two", "Two", "TWO"], word) {
        "2"
    } else if List.contains(["three", "Three", "THREE"], word) {
        "3"
    } else if List.contains(["four", "Four", "FOUR"], word) {
        "4"
    } else if List.contains(["five", "Five", "FIVE"], word) {
        "5"
    } else if List.contains(["six", "Six", "SIX"], word) {
        "6"
    } else if List.contains(["seven", "Seven", "SEVEN"], word) {
        "7"
    } else if List.contains(["eight", "Eight", "EIGHT"], word) {
        "8"
    } else if List.contains(["nine", "Nine", "NINE"], word) {
        "9"
    } else if List.contains(["ten", "Ten", "TEN"], word) {
        "10"
    } else {
        word
    }
}

help_text : Str
help_text = "GOAL: highest total after hand 19; exact bid scores 10+bid, a miss 0; GRADE S-F from your score minus debt. COMMANDS: as p1..p5|spectator (pick your seat before bidding; locked after, so CPU hands stay hidden) | seats <3-5> (before bidding) | bid <0-hand size> | play <card> | cpu (other seats) | hint (1 per hand, your turn, +5 debt) | next (after the match: win escalates seats/handicap, lose eases seats) | reset (new deal, +25 debt mid-match) | new <seed> (+30 debt mid-match) | quit (mid-match forfeit = recorded loss). Buttons work verbatim, capitals/brackets too. Cards are rank then suit: 2C, 10D or TD, QS, AH"

## Pick your seat (or spectator) before the first bid, or after the match
## when every hand is revealed. Once bidding starts the viewer is locked:
## switching seats would reveal a CPU hand. Spectating mid-match is fine,
## and you may return to your own seat, but `cpu` never plays it for you.
handle_as : Model, Str -> Model
handle_as = |model, raw_who| {
    who = seat_word(raw_who)
    idx = seat_index(who)
    if !(idx < model.seats or who == "spectator") {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    } else if model.phase == "over" {
        { ..model, viewer: who, human: if idx < model.seats { idx } else { max_seats }, last_msg: "VIEWER ${who}" }
    } else if untouched(model) and (who == model.viewer or !List.any(model.journal, |line| line == "seat picked")) {
        # One seat pick per attempt: cycling `as` before bidding would
        # reveal every hand. Reset (priced, re-dealt) to pick again.
        picked = log(model, "seat picked")
        { ..picked, viewer: who, human: if idx < model.seats { idx } else { max_seats }, last_msg: "VIEWER ${who}" }
    } else if who == "spectator" or idx == model.human {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: viewer_locked ${seat_name(model.human)} CPU hands stay hidden" }
    }
}

## Whether no bid has been made in the match yet.
untouched : Model -> Bool
untouched = |model| model.hand_no == 1 and model.phase == "bid" and List.all(model.bids, |b| b == no_bid)

handle_seats : Model, Str -> Model
handle_seats = |model, text| {
    n = RocText.digits_u64_or(number_text(text), 12, 0)
    if !(untouched(model)) {
        { ..model, last_msg: "ERROR: seats_fixed_once_bidding_starts" }
    } else if n < 3 or n > max_seats {
        { ..model, last_msg: "ERROR: seats_must_be_3_to_5" }
    } else {
        keep = model.viewer == "spectator" or seat_index(model.viewer) < n
        fresh = new_match_full(model.seed, n, if keep { model.viewer } else { "p1" }, next_attempt(model.attempt), model.debt)
        human = if model.human < n { model.human } else if model.human >= max_seats { max_seats } else { 0 }
        { ..fresh, steps: model.steps, human: human, last_msg: "SEATS ${U64.to_str(n)} ${fresh.last_msg}" }
    }
}

## A fresh seed mid-match is seed-shopping / escaping a loss: it costs
## debt that carries into the new match, and the attempt salt means the
## chosen seed never deals its canonical board. After the match it is free.
handle_new : Model, Str -> Model
handle_new = |model, text| {
    seed = RocText.digits_u64_or(text, 12, 0)
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        debt = if model.phase == "over" { 0 } else { add_debt(model.debt, 30) }
        fresh = new_match_full(normalize_seed(seed), model.seats, model.viewer, next_attempt(model.attempt), debt)
        { ..fresh, steps: model.steps, human: model.human, last_msg: "NEW match seats=${U64.to_str(model.seats)} debt=${U64.to_str(debt)} ${fresh.last_msg}" }
    }
}

## Estimated tricks in a hand: aces and trump honours count most.
cpu_bid : Model, U64 -> U64
cpu_bid = |model, seat| {
    points = List.fold(hand_of(model, seat), 0, |acc, c| acc + (if rank(c) == 12 { 2 } else if rank(c) == 11 { 1 } else if suit(c) == trump_suit(model) and rank(c) >= 9 { 1 } else { 0 }))
    est = (points + 1) / 2
    size = hand_size(model.hand_no)
    if est > size { size } else { est }
}

## The card the CPU plays for `seat`: duck once its bid is made, else the
## cheapest card that takes the trick so far, else shed low.
cpu_card : Model, U64 -> U64
cpu_card = |model, seat| {
    legal = legal_cards(model, seat)
    low = List.fold(legal, 52, |acc, c| if acc == 52 or rank(c) < rank(acc) { c } else { acc })
    high = List.fold(legal, 52, |acc, c| if acc == 52 or rank(c) > rank(acc) { c } else { acc })
    need = at(model.bids, seat) > at(model.won, seat)
    winners = List.keep_if(legal, |c| trick_winner(List.append(model.trick, { seat: seat, card: c }), trump_suit(model)).seat == seat)
    cheap_win = List.fold(winners, 52, |acc, c| if acc == 52 or rank(c) < rank(acc) { c } else { acc })
    if !need {
        low
    } else if List.is_empty(model.trick) {
        high
    } else if cheap_win != 52 {
        cheap_win
    } else {
        low
    }
}

## Play the current seat by CPU, so one human can play solo: bid/play for
## your own seat, `cpu` for every other seat. Viewer is restored.
handle_cpu : Model -> Model
handle_cpu = |model| {
    if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over [Next] starts a new match, [Reset] replays this setup" }
    } else if model.human == model.turn {
        { ..model, last_msg: "ERROR: cpu_plays_other_seats ${seat_name(model.turn)} is your turn: bid/play yourself or [Hint]" }
    } else {
        seat = model.turn
        acting = { ..model, viewer: seat_name(seat) }
        result = if model.phase == "bid" { handle_bid(acting, U64.to_str(cpu_bid(model, seat))) } else { handle_play(acting, card_name(cpu_card(model, seat))) }
        { ..result, viewer: model.viewer, last_msg: "CPU ${result.last_msg}" }
    }
}

hint_mark : Model, U64 -> Str
hint_mark = |model, seat| "hint ${seat_name(seat)} hand ${U64.to_str(model.hand_no)}"

hint_used : Model -> Bool
hint_used = |model| List.any(model.journal, |line| line == hint_mark(model, acting_seat(model)))

## Suggest the viewer's bid/card without changing the game. Only the seat
## on turn may ask, so no hidden hand is revealed, only once per hand per
## seat, and each hint costs 5 debt against the grade. The journal mark
## and the debt both survive snapshot/restore and reset.
handle_hint : Model -> Model
handle_hint = |model| {
    seat = acting_seat(model)
    mark = hint_mark(model, seat)
    if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over [Next] starts a new match, [Reset] replays this setup" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: hint_only_on_your_turn ${seat_name(model.turn)}" }
    } else if hint_used(model) {
        { ..model, last_msg: "ERROR: hint_already_used_this_hand ${seat_name(seat)} (1 per hand)" }
    } else if model.phase == "bid" {
        priced = { ..log(model, mark), debt: add_debt(model.debt, 5), hints: model.hints + 1 }
        { ..priced, last_msg: "HINT bid ${U64.to_str(cpu_bid(model, seat))} debt=${U64.to_str(priced.debt)} (exact bid scores 10+bid, a miss scores 0; 1 hint per hand, +5 debt)" }
    } else {
        priced = { ..log(model, mark), debt: add_debt(model.debt, 5), hints: model.hints + 1 }
        { ..priced, last_msg: "HINT play ${card_name(cpu_card(model, seat))} debt=${U64.to_str(priced.debt)} (bid ${U64.to_str(at(model.bids, seat))}, taken ${U64.to_str(at(model.won, seat))}; 1 hint per hand, +5 debt)" }
    }
}

## After the match, judged on the human seat: a win escalates (one more
## seat, up to five, then a 15-debt champion handicap), a loss eases (one
## fewer seat, down to three), a spectator just gets a fresh deal. Every
## next is a fresh seed and a salted attempt, never an identical replay.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        { ..model, last_msg: "ERROR: match_in_progress" }
    } else {
        idx = model.human
        won_match = idx < model.seats and model.forfeited == 0 and List.contains(model.winners, idx)
        lost_match = idx < model.seats and !won_match
        seats = if won_match and model.seats < max_seats {
            model.seats + 1
        } else if lost_match and model.seats > 3 {
            model.seats - 1
        } else {
            model.seats
        }
        debt = if won_match and model.seats >= max_seats { 15 } else { 0 }
        human = if model.human < seats { model.human } else if model.human >= max_seats { max_seats } else { 0 }
        viewer = if seat_index(model.viewer) < seats or model.viewer == "spectator" { model.viewer } else { seat_name(human) }
        fresh = new_match_full(normalize_seed(model.seed + 1), seats, viewer, next_attempt(model.attempt), debt)
        label = if won_match and seats > model.seats {
            "NEXT escalated seats=${U64.to_str(seats)} match"
        } else if won_match and debt > 0 {
            "NEXT champion handicap debt=${U64.to_str(debt)} seats=${U64.to_str(seats)} match"
        } else if won_match {
            "NEXT rematch seats=${U64.to_str(seats)} match"
        } else if lost_match and seats < model.seats {
            "NEXT eased seats=${U64.to_str(seats)} match"
        } else if lost_match {
            "NEXT retry seats=${U64.to_str(seats)} match"
        } else {
            "NEXT match"
        }
        { ..fresh, steps: model.steps, human: human, last_msg: "${label} ${fresh.last_msg}" }
    }
}

## Restart the same setup at any point, but never the identical board:
## the attempt salt re-deals, and resetting mid-match (peeking, then
## replaying) costs 25 debt that survives into the new attempt. After
## the match the result stands and reset is free.
handle_reset : Model -> Model
handle_reset = |model| {
    debt = if model.phase == "over" { 0 } else { add_debt(model.debt, 25) }
    fresh = new_match_full(model.seed, model.seats, model.viewer, next_attempt(model.attempt), debt)
    { ..fresh, steps: model.steps, human: model.human, last_msg: "RESET match seats=${U64.to_str(model.seats)} debt=${U64.to_str(debt)} ${fresh.last_msg}" }
}

## Quitting mid-match is a forfeit: a recorded loss for the human seat,
## every other seat a winner, +50 debt. It cannot escape a loss. After
## the match, or for a pure spectator, quit just ends the session.
handle_quit : Model -> Model
handle_quit = |model| {
    if model.phase == "over" or model.human >= model.seats {
        { ..model, last_msg: "BYE oh-hell" }
    } else {
        winners = List.keep_if(RocList.indices(model.seats), |seat| seat != model.human)
        debt = add_debt(model.debt, 50)
        over = log({ ..model, phase: "over", winners: winners, forfeited: model.human + 1, debt: debt }, "match forfeited by ${seat_name(model.human)}, recorded loss, debt ${U64.to_str(debt)}")
        { ..over, last_msg: "FORFEIT ${seat_name(model.human)} recorded loss debt=${U64.to_str(debt)} ${buttons_for(over)}" }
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
    bid = RocText.digits_u64_or(number_text(text), 12, no_bid)
    if seat >= model.seats {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "bid" {
        { ..model, last_msg: "ERROR: not_bidding" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else if bid > size {
        { ..model, last_msg: "ERROR: bid_must_be_0_to_${U64.to_str(size)}" }
    } else {
        bids = RocList.replace_at(model.bids, seat, bid)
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
    if !List.contains(hand, card) {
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
                hands: RocList.replace_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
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
    won = RocList.replace_at(model.won, winner, at(model.won, winner) + 1)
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
    seats = RocList.indices(model.seats)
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
        { ..over, last_msg: "OVER ${names} ${word} ${score_text} commitment ${check} ${score_line(over)} ${grade_line(over)} ${buttons_for(over)}" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}. ${next.last_msg}" }
    }
}

scores_text : List(U64) -> Str
scores_text = |scores| Str.join_with(List.map_with_index(scores, |s, i| "${seat_name(i)}=${U64.to_str(s)}"), " ")

# --- Projection ----------------------------------------------------------------

leader_seat : Model -> U64
leader_seat = |model| List.fold(RocList.indices(model.seats), 0, |acc, s| if at(model.scores, s) > at(model.scores, acc) { s } else { acc })

## The declared button row, state- and viewer-aware: every listed label
## works verbatim in exactly this state, and no dead button is listed.
## [Cpu] only when another seat is on turn, [Hint] only on your turn with
## this hand's hint unspent, [Next] only once the match is over.
buttons_for : Model -> Str
buttons_for = |model| {
    if model.phase == "over" {
        "Buttons: [Next] [Reset] [Help] [Quit]"
    } else if acting_seat(model) == model.turn and !hint_used(model) {
        "Buttons: [Hint] [Help] [Reset] [Quit]"
    } else if model.human != model.turn {
        "Buttons: [Cpu] [Help] [Reset] [Quit]"
    } else {
        "Buttons: [Help] [Reset] [Quit]"
    }
}

## Net score: gross points minus debt, floored at zero.
net_score : Model, U64 -> U64
net_score = |model, idx| if at(model.scores, idx) > model.debt { at(model.scores, idx) - model.debt } else { 0 }

## Grade bands on a full-match net score. Every band is reachable: a
## perfect match nets up to 290, a scoreless one 0.
grade_letter : U64 -> Str
grade_letter = |net| if net >= 200 { "S" } else if net >= 160 { "A" } else if net >= 120 { "B" } else if net >= 80 { "C" } else if net >= 40 { "D" } else { "F" }

## Hands fully scored so far.
completed_hands : Model -> U64
completed_hands = |model| if model.phase == "over" and model.forfeited == 0 { total_hands } else if model.hand_no > 0 { model.hand_no - 1 } else { 0 }

score_line : Model -> Str
score_line = |model| {
    if model.human < model.seats {
        "SCORE: ${seat_name(model.human)}=${U64.to_str(at(model.scores, model.human))} debt=${U64.to_str(model.debt)} net=${U64.to_str(net_score(model, model.human))} leader ${seat_name(leader_seat(model))}=${U64.to_str(at(model.scores, leader_seat(model)))}"
    } else {
        "SCORE: leader ${seat_name(leader_seat(model))}=${U64.to_str(at(model.scores, leader_seat(model)))} debt=${U64.to_str(model.debt)}"
    }
}

## Current grade: net score projected over the full 19 hands at the
## present pace (exact once the match ends); "-" before any hand scores.
grade_line : Model -> Str
grade_line = |model| {
    done = completed_hands(model)
    if model.human >= model.seats {
        "GRADE: - (spectator) bands S>=200 A>=160 B>=120 C>=80 D>=40 F<40 net"
    } else if model.forfeited > 0 {
        "GRADE: F (forfeit) net=${U64.to_str(net_score(model, model.human))} bands S>=200 A>=160 B>=120 C>=80 D>=40 F<40"
    } else if done == 0 {
        "GRADE: - (no hand scored yet) bands S>=200 A>=160 B>=120 C>=80 D>=40 F<40 net"
    } else {
        projected = net_score(model, model.human) * total_hands / done
        "GRADE: ${grade_letter(projected)} projected net=${U64.to_str(projected)} bands S>=200 A>=160 B>=120 C>=80 D>=40 F<40"
    }
}

## Viewer-scoped warnings: the exact bid already gone or about to be, a
## final hand trailing the leader, and the win/lose result once over.
## Uses only public bids/tricks/scores, never a hidden hand.
danger_lines : Model, U64 -> List(Str)
danger_lines = |model, idx| {
    bid = at(model.bids, idx)
    took = at(model.won, idx)
    remaining = if hand_size(model.hand_no) > model.tricks { hand_size(model.hand_no) - model.tricks } else { 0 }
    if model.phase == "over" {
        if idx < model.seats and List.contains(model.winners, idx) {
            ["RESULT: YOU WIN - [Next] escalates, [Reset] replays this setup"]
        } else if idx < model.seats {
            ["RESULT: YOU LOSE - [Next] eases to fewer seats on a fresh deal, [Reset] replays this setup"]
        } else {
            ["RESULT: match over - [Next] new match, [Reset] replays this setup"]
        }
    } else if idx >= model.seats {
        []
    } else if model.phase == "play" and took > bid {
        ["DANGER: ${seat_name(idx)} took ${U64.to_str(took)}, over bid ${U64.to_str(bid)} - exact bid is gone this hand, play to spoil the leader"]
    } else if model.phase == "play" and took + remaining < bid {
        ["DANGER: ${seat_name(idx)} took ${U64.to_str(took)} with ${U64.to_str(remaining)} tricks left, cannot reach bid ${U64.to_str(bid)} - exact bid is gone this hand"]
    } else if model.phase == "play" and took == bid and remaining > 0 {
        ["DANGER: ${seat_name(idx)} is exactly on bid ${U64.to_str(bid)} - must duck every remaining trick"]
    } else if model.hand_no == total_hands and at(model.scores, idx) < at(model.scores, leader_seat(model)) {
        ["DANGER: final hand and ${seat_name(idx)}=${U64.to_str(at(model.scores, idx))} trails leader ${seat_name(leader_seat(model))}=${U64.to_str(at(model.scores, leader_seat(model)))} - an exact bid is needed"]
    } else {
        []
    }
}

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    seats = RocList.indices(model.seats)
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
            "GOAL: highest total after hand ${U64.to_str(total_hands)} wins; exact bid scores 10+bid, a miss 0; leader ${seat_name(leader_seat(model))}=${U64.to_str(at(model.scores, leader_seat(model)))}; ${U64.to_str(total_hands - model.hand_no)} hands after this",
            score_line(model),
            grade_line(model),
            buttons_for(model),
        ],
        List.concat(danger_lines(model, idx), last),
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
layout = |model, width, height| Panel.seated_table({ title: "Oh Hell", app_id: "oh-hell", viewer: model.viewer, message: model.last_msg, table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: counts, the up-card, bids, tricks,
## scores, the open trick, the commitment and the journal, whose reveals
## come after the hand ends.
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
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(model.seats), |s| num(List.len(hand_of(model, s))))) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, |b| RocJson.String(bid_word(b)))) },
    { key: "tricks_won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "attempt", value: num(model.attempt) },
    { key: "debt", value: num(model.debt) },
    { key: "hints", value: num(model.hints) },
    { key: "forfeited", value: num(model.forfeited) },
    { key: "score_line", value: RocJson.String(score_line(model)) },
    { key: "grade_line", value: RocJson.String(grade_line(model)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("oh-hell") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(RocList.indices(model.seats), |s| RocJson.String(seat_name(s)))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { Str.join_with(List.map(model.winners, seat_name), " ") } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

cards_json : List(List(U64)) -> RocJson
cards_json = |lists| RocJson.Array(List.map(lists, |cards| RocJson.String(deck_text(cards))))

plays_text : List(Play) -> Str
plays_text = |plays| Str.join_with(List.map(plays, |p| "${seat_name(p.seat)}:${card_name(p.card)}"), " ")

## Additive snapshot fields only: attempt/debt/hints/forfeited appear
## only when nonzero, and human only when spectating your own match, so a
## clean legacy snapshot is byte-identical and legacy snapshots restore.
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
id_raw_snapshot = |model| {
    optional = List.concat(
        List.concat(
            if model.attempt > 0 { [{ key: "attempt", value: num(model.attempt) }] } else { [] },
            if model.debt > 0 { [{ key: "debt", value: num(model.debt) }] } else { [] },
        ),
        List.concat(
            List.concat(
                if model.hints > 0 { [{ key: "hints", value: num(model.hints) }] } else { [] },
                if model.forfeited > 0 { [{ key: "forfeited", value: num(model.forfeited) }] } else { [] },
            ),
            if model.viewer == "spectator" and model.human < model.seats { [{ key: "human", value: num(model.human) }] } else { [] },
        ),
    )
    RocJson.encode_or(RocJson.Object(List.concat([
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
        { key: "journal", value: RocJson.from_strings(model.journal) },
        { key: "steps", value: num(model.steps) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ], optional)), "{}")
}

## Best possible total through `done` scored hands (exact bid of the full
## hand size every hand): the reachable bound for any stored score.
max_score_through : U64 -> U64
max_score_through = |done| List.fold(RocList.indices(done), 0, |acc, i| acc + 10 + hand_size(i + 1))

## A restore rebuilds the deal from the seed, attempt and hand number, so
## the deck, commitment, up-card and original hands are always the
## dealer's own, then checks reachable state only: every stored card was
## dealt to the seat holding/playing it, per-seat counts, bid pattern,
## trick order and follow-suit, last trick, scores within the attainable
## bound, and winners exactly the argmax (or the forfeit set). All bounds
## are checked before any subtraction or sum that could overflow.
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
        if RocJson.get_string_or(obj, "v", "") != "OHHELL1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            seats = RocJson.get_u64_or(obj, "seats", 0)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            phase = RocJson.get_string_or(obj, "phase", "")
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            attempt = RocJson.get_u64_or(obj, "attempt", 0)
            debt = RocJson.get_u64_or(obj, "debt", 0)
            hints = RocJson.get_u64_or(obj, "hints", 0)
            forfeited = RocJson.get_u64_or(obj, "forfeited", 0)
            human_raw = RocJson.get_u64_or(obj, "human", 999)
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed > 1000000006 or seats < 3 or seats > max_seats or hand_no == 0 or hand_no > total_hands or !List.any(["bid", "play", "over"], |ph| ph == phase) or attempt > 9999 or debt > max_debt or debt % 5 != 0 or hints > hand_no or forfeited > seats or steps > 100000000 or (forfeited > 0 and phase != "over") {
                init(0)
            } else {
                dealt = deal({ ..new_match_full(seed, seats, "p1", attempt, 0), hand_no: hand_no - 1 })
                size = hand_size(hand_no)
                hands = List.map(RocJson.get_array_or(obj, "hands", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                bids = List.map(RocJson.get_array_or(obj, "bids", []), |v| json_num_or(v, no_bid))
                trick = parse_plays(RocJson.get_string_or(obj, "trick", ""))
                last_trick = parse_plays(RocJson.get_string_or(obj, "last_trick", ""))
                won = List.map(RocJson.get_array_or(obj, "won", []), |v| json_num(v))
                scores = List.map(RocJson.get_array_or(obj, "scores", []), |v| json_num(v))
                winners = List.map(RocJson.get_array_or(obj, "winners", []), |v| json_num_or(v, max_seats))
                tricks = RocJson.get_u64_or(obj, "tricks", 0)
                turn = RocJson.get_u64_or(obj, "turn", 0)
                last_winner = RocJson.get_u64_or(obj, "last_winner", 0)
                first = first_seat(hand_no, seats)
                all_bid = List.len(bids) == seats and List.all(bids, |b| b != no_bid)
                made = if turn < seats { (turn + seats - first) % seats } else { 0 }
                bid_pattern_ok = List.all(RocList.indices(seats), |seat| (at(bids, seat) != no_bid) == ((seat + seats - first) % seats < made))
                in_trick = |seat| List.any(trick, |play| play.seat == seat)
                expected_held = |seat| if tricks > size or (tricks == size and in_trick(seat)) { 999 } else { size - tricks - (if in_trick(seat) { 1 } else { 0 }) }
                held = List.fold(hands, List.map(trick, |play| play.card), |acc, h| List.concat(acc, h))
                safe_tricks = if tricks > size { size } else { tricks }
                shape_ok = List.len(hands) == seats and List.len(bids) == seats and List.len(won) == seats and List.len(scores) == seats and tricks <= size and turn < seats and last_winner < seats and List.len(trick) < seats
                counts_ok = List.all(RocList.indices(seats), |seat| List.len(list_at(hands, seat)) == expected_held(seat))
                owned_ok = List.all(RocList.indices(seats), |seat| List.all(list_at(hands, seat), |c| List.contains(list_at(dealt.dealt, seat), c))) and List.all(trick, |play| play.seat < seats and List.contains(list_at(dealt.dealt, play.seat), play.card))
                cards_ok = distinct(held) == List.len(held) and List.len(held) == seats * size - safe_tricks * seats
                bids_ok = List.all(bids, |b| b <= size or b == no_bid) and (if phase == "bid" { !all_bid and bid_pattern_ok and tricks == 0 and List.is_empty(trick) } else if phase == "play" { all_bid and tricks < size } else if forfeited > 0 { (all_bid or bid_pattern_ok) and tricks < size } else { all_bid and hand_no == total_hands and tricks == size and List.is_empty(trick) })
                won_sum = List.fold(won, 0, |acc, w| if acc > 100 or w > 100 { 101 } else { acc + w })
                won_ok = won_sum == tricks and List.all(won, |w| w <= size) and (tricks == 0 or at(won, last_winner) >= 1)
                done = if phase == "over" and forfeited == 0 { total_hands } else { hand_no - 1 }
                scores_ok = List.all(scores, |score| score <= max_score_through(done))
                best = List.fold(scores, 0, |acc, score| if score > acc { score } else { acc })
                expected_winners = if phase != "over" {
                    []
                } else if forfeited > 0 {
                    List.keep_if(RocList.indices(seats), |seat| seat + 1 != forfeited)
                } else {
                    List.keep_if(RocList.indices(seats), |seat| at(scores, seat) == best)
                }
                winners_ok = winners == expected_winners
                leader = if tricks == 0 { first } else { last_winner }
                trick_ok = if List.is_empty(trick) {
                    if all_bid and tricks > 0 { turn == last_winner } else if all_bid { turn == first } else { Bool.True }
                } else {
                    all_bid and List.all(List.map_with_index(trick, |play, i| play.seat == (leader + i) % seats), |ok| ok) and turn == (leader + List.len(trick)) % seats and distinct(List.map(trick, |play| play.seat)) == List.len(trick) and (match List.first(trick) {
                        Err(_) => Bool.False
                        Ok(lead) => List.all(trick, |play| suit(play.card) == suit(lead.card) or !List.any(list_at(hands, play.seat), |c| suit(c) == suit(lead.card)))
                    })
                }
                last_ok = if tricks > 0 {
                    List.len(last_trick) == seats and distinct(List.map(last_trick, |play| play.seat)) == seats and List.all(last_trick, |play| play.seat < seats and List.contains(list_at(dealt.dealt, play.seat), play.card) and !List.contains(held, play.card)) and trick_winner(last_trick, trump_suit(dealt)).seat == last_winner
                } else {
                    List.is_empty(last_trick) or (hand_no > 1 and List.len(last_trick) == seats and distinct(List.map(last_trick, |play| play.seat)) == seats and distinct(List.map(last_trick, |play| play.card)) == seats and List.any(last_trick, |play| play.seat == last_winner))
                }
                hint_marks = List.len(List.keep_if(Panel.journal_read(obj, max_journal), |line| Str.starts_with(line, "hint ")))
                hints_ok = hint_marks <= hints and debt >= hints * 5
                viewer_ok = seat_index(viewer) < seats or viewer == "spectator"
                human = if human_raw == 999 {
                    if seat_index(viewer) < seats { seat_index(viewer) } else { max_seats }
                } else {
                    human_raw
                }
                human_ok = (human < seats or human == max_seats) and (viewer == "spectator" or human == seat_index(viewer)) and (human_raw == 999 or viewer == "spectator")
                if !shape_ok or !counts_ok or !owned_ok or !cards_ok or !bids_ok or !won_ok or !scores_ok or !winners_ok or !trick_ok or !last_ok or !viewer_ok or !human_ok or !hints_ok {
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
                        last_winner: last_winner,
                        tricks: tricks,
                        won: won,
                        scores: scores,
                        winners: winners,
                        viewer: viewer,
                        journal: Panel.journal_read(obj, max_journal),
                        steps: steps,
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY oh-hell")),
                        debt: debt,
                        hints: hints,
                        forfeited: forfeited,
                        human: human,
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
    Ok(s) => RocText.digits_u64_or(s, 12, fallback)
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

# --- SHA-256 ---------------------------------------------------------------

mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## The seat on turn bids `word`, acting directly (the viewer is locked
## mid-match, so tests set the acting seat on the record itself).
bid_turn : Model, Str -> Model
bid_turn = |model, word| run({ ..model, viewer: seat_name(model.turn), human: model.turn }, ["bid ${word}"])

## Every seat bids the same number in turn.
bid_all : Model, Str -> Model
bid_all = |model, word| List.fold(RocList.indices(model.seats), model, |m, _| bid_turn(m, word))

## The seat on turn plays its first legal card, `count` times.
autoplay : Model, U64 -> Model
autoplay = |model, count| {
    if count == 0 or model.phase != "play" {
        model
    } else {
        seat = model.turn
        card = List.first(legal_cards(model, seat)) ?? 52
        autoplay(run({ ..model, viewer: seat_name(seat), human: seat }, ["play ${card_name(card)}"]), count - 1)
    }
}

## Bid 0 everywhere and play out the current hand.
play_hand : Model -> Model
play_hand = |model| autoplay(bid_all(model, "0"), model.seats * hand_size(model.hand_no))

## Bid 0 everywhere and play the whole match to completion.
play_match : Model -> Model
play_match = |model| if model.phase == "over" { model } else { play_match(play_hand(model)) }

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
expect parse_card("10s") == parse_card("TS") and parse_card("1S") == 52 and parse_card("") == 52

# The ladder climbs 1 to 10 and falls back to 1 over 19 hands.
expect List.map(List.map(RocList.indices(19), |i| i + 1), hand_size) == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]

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
    m2 = bid_turn(m0, "4")
    m3 = run(m0, ["as spectator", "bid 1"])
    m4 = bid_turn(bid_turn(bid_turn(bid_turn(m0, "2"), "0"), "1"), "3")
    m1.last_msg == "ERROR: not_your_turn p4"
    and m2.last_msg == "ERROR: bid_must_be_0_to_3"
    and m3.last_msg == "ERROR: spectator_cannot_act"
    and m4.phase == "play"
    and m4.bids == [0, 1, 3, 2]
    and m4.turn == 3
    and m4.last_msg == "BID p3 3 total 6 of 3 PLAY p4 leads"
    and Str.contains(Str.join_with(projection(m4, "spectator"), "\n"), "bids: p1=0 p2=1 p3=3 p4=2")
    and run({ ..m4, viewer: "p1", human: 0 }, ["bid 1"]).last_msg == "ERROR: not_bidding"
}

# Any card may be led, trump included; a seat that can follow suit must.
expect {
    base = bid_all(deal({ ..init(7), hand_no: 1 }), "0")
    hand = [parse_card("3S"), parse_card("5C")]
    m = { ..base, hands: RocList.replace_at(base.hands, 0, hand), trick: [], turn: 0, viewer: "p1" }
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
    script = ["seats 3", "as p2", "bid 1"]
    bid_states = List.fold(script, [run(init(9), ["help"])], |acc, line| List.append(acc, update(List.last(acc) ?? init(0), 1, line)))
    states = List.append(List.append(bid_states, bid_turn(List.last(bid_states) ?? init(0), "0")), bid_turn(bid_turn(List.last(bid_states) ?? init(0), "0"), "0"))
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
    stolen = snapshot({ ..m, hands: RocList.replace_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    early = snapshot({ ..m, winners: [0] })
    m.phase == "play"
    and List.len(m.trick) == 2
    and snapshot(back) == snapshot(m)
    and snapshot(restore(stolen)) == snapshot(init(0))
    and snapshot(restore(early)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}

# Solo CPU + hint + next (lane SK, updated lane WK): cpu bids/plays the
# other seats but refuses the viewer's own turn, hint answers only the
# seat on turn and only once per hand, next after a win escalates seats.
expect {
    others_bid = List.fold(RocList.indices(3), init(7), |acc, _| update(acc, 1, "cpu"))
    own_turn = run(others_bid, ["cpu"])
    bid_done = run(others_bid, ["bid 0"])
    others_played = List.fold(RocList.indices(3), bid_done, |acc, _| update(acc, 1, "cpu"))
    m = autoplay(others_played, 1)
    hinted = run(init(7), ["as p2", "hint"])
    hint_twice = run(hinted, ["hint"])
    refused = run(init(7), ["as p1", "hint"])
    over = { ..init(7), phase: "over", winners: [0] }
    nxt = run(over, ["next"])
    m.hand_no == 2 and m.phase == "bid"
    and Str.starts_with(own_turn.last_msg, "ERROR: cpu_plays_other_seats")
    and Str.starts_with(hinted.last_msg, "HINT bid ") and hinted.debt == 5 and hinted.hints == 1
    and Str.starts_with(hint_twice.last_msg, "ERROR: hint_already_used_this_hand")
    and Str.contains(Str.join_with(hinted.journal, "\n"), "hint p2 hand 1")
    and Str.starts_with(refused.last_msg, "ERROR: hint_only_on_your_turn")
    and nxt.seed == 8 and nxt.seats == 5 and nxt.phase == "bid" and Str.starts_with(nxt.last_msg, "NEXT escalated seats=5")
    and Str.contains(Str.join_with(projection(init(7), "p1"), "\n"), "Buttons: [Cpu] [Help] [Reset] [Quit]")
    and !Str.contains(Str.join_with(projection(init(7), "p1"), "\n"), "[Next]")
    and Str.contains(Str.join_with(projection(over, "p1"), "\n"), "Buttons: [Next] [Reset] [Help] [Quit]")
    and run(init(7), ["next"]).last_msg == "ERROR: match_in_progress"
}

# Buttons/aliases/feedback (lane WK): every advertised label works
# verbatim and capitalised, word numbers and capital seats canonicalise,
# and empty/extra/unknown input is refused with a message, never silent.
# GOAL is always shown; DANGER fires when the exact bid is gone or must
# be ducked home.
expect {
    m0 = init(7)
    over_bid = { ..m0, phase: "play", bids: [0, 0, 0, 0], won: [1, 0, 0, 0] }
    on_bid = { ..m0, phase: "play", bids: [0, 0, 0, 0], won: [0, 0, 0, 0] }
    snapshot(run(m0, ["[Cpu]"])) == snapshot(run(m0, ["cpu"]))
    and snapshot(run(m0, ["CPU"])) == snapshot(run(m0, ["cpu"]))
    and run(m0, ["[Help]"]).last_msg == help_text
    and run(m0, ["h"]).last_msg == help_text
    and run(m0, ["as P2", "[Bid] one"]).bids == [99, 1, 99, 99]
    and run(m0, ["SEATS three"]).seats == 3
    and Str.starts_with(run(m0, [""]).last_msg, "ERROR: empty_command")
    and Str.starts_with(run(m0, ["bid"]).last_msg, "ERROR: usage bid")
    and Str.starts_with(run(m0, ["hint now"]).last_msg, "ERROR: usage hint")
    and Str.starts_with(run(m0, ["frobnicate"]).last_msg, "ERROR: unknown_command")
    and Str.contains(Str.join_with(projection(m0, "p1"), "\n"), "GOAL: highest total after hand 19")
    and Str.contains(Str.join_with(projection(over_bid, "p1"), "\n"), "DANGER: p1 took 1, over bid 0")
    and Str.contains(Str.join_with(projection(on_bid, "p1"), "\n"), "DANGER: p1 is exactly on bid 0")
    and !Str.contains(Str.join_with(projection(m0, "spectator"), "\n"), "DANGER:")
}

# Win and lose to completion (lane WK): the final hand played out with
# p1 far ahead ends YOU WIN with an escalating [Next] and a setup-
# preserving [Reset]; p2 far ahead ends YOU LOSE with a retrying [Next]
# at the same seat count and the same [Reset].
expect {
    last = deal({ ..init(7), hand_no: 18 })
    win = play_hand({ ..last, scores: [1000, 0, 0, 0] })
    lose = play_hand({ ..last, scores: [0, 1000, 0, 0] })
    win_next = run(win, ["as p1", "[Next]"])
    win_reset = run(win, ["as p1", "[Reset]"])
    lose_next = run(lose, ["as p1", "[Next]"])
    lose_reset = run(lose, ["as p1", "[Reset]"])
    win.phase == "over" and win.winners == [0]
    and Str.contains(win.last_msg, "Buttons: [Next] [Reset] [Help] [Quit]") and Str.contains(win.last_msg, "SCORE:") and Str.contains(win.last_msg, "GRADE:")
    and Str.contains(Str.join_with(projection(run(win, ["as p1"]), "p1"), "\n"), "SCORE: p1=")
    and Str.contains(Str.join_with(projection(run(win, ["as p1"]), "p1"), "\n"), "GRADE: S")
    and Str.contains(Str.join_with(projection(win, "p1"), "\n"), "RESULT: YOU WIN")
    and win_next.seed == 8 and win_next.seats == 5 and win_next.hand_no == 1 and win_next.phase == "bid" and win_next.attempt == 1 and win_next.debt == 0
    and Str.starts_with(win_next.last_msg, "NEXT escalated seats=5")
    and win_reset.seed == 7 and win_reset.seats == 4 and win_reset.viewer == "p1" and win_reset.hand_no == 1
    and win_reset.scores == [0, 0, 0, 0] and win_reset.attempt == 1 and win_reset.debt == 0 and Str.starts_with(win_reset.last_msg, "RESET match seats=4")
    and lose.phase == "over" and lose.winners == [1]
    and Str.contains(Str.join_with(projection(lose, "p1"), "\n"), "RESULT: YOU LOSE") and Str.contains(Str.join_with(projection(run(lose, ["as p1"]), "p1"), "\n"), "GRADE: F")
    and lose_next.seed == 8 and lose_next.seats == 3 and lose_next.hand_no == 1 and lose_next.phase == "bid"
    and Str.starts_with(lose_next.last_msg, "NEXT eased seats=3")
    and lose_reset.seed == 7 and lose_reset.seats == 4 and lose_reset.viewer == "p1"
    and Str.starts_with(lose_reset.last_msg, "RESET match seats=4")
}

# A whole 19-hand match played to completion (lane WK) ends over with a
# winner and points scored; from there [Next] and [Reset] both start a
# fresh first hand, and the finished state survives snapshot/restore in
# the unchanged OHHELL1 format.
expect {
    m = play_match(init(7))
    spectated = { ..m, viewer: "spectator", human: max_seats }
    nxt = run(spectated, ["[Next]"])
    rst = run(spectated, ["[Reset]"])
    m.phase == "over" and m.hand_no == 19 and !List.is_empty(m.winners)
    and List.fold(m.scores, 0, |acc, s| acc + s) > 0
    and Str.contains(Str.join_with(projection(m, "spectator"), "\n"), "RESULT: match over")
    and nxt.hand_no == 1 and nxt.phase == "bid" and nxt.seats == 4 and nxt.seed == 8 and nxt.attempt == 1
    and rst.hand_no == 1 and rst.phase == "bid" and rst.seats == 4 and rst.seed == 7 and rst.attempt == 1
    and Str.contains(Str.join_with(projection(m, "spectator"), "\n"), "SCORE:") and Str.contains(Str.join_with(projection(m, "spectator"), "\n"), "GRADE:")
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Buttons are state-aware and verbatim (second pass): [Cpu] only when
# another seat is on turn, [Hint] only on your turn with the hint
# unspent, [Next] only once over; every listed button actually works.
expect {
    m0 = init(7)
    own = run(m0, ["as p2"])
    hinted = run(own, ["[Hint]"])
    over = { ..m0, phase: "over", winners: [0] }
    buttons_for(m0) == "Buttons: [Cpu] [Help] [Reset] [Quit]"
    and !Str.starts_with(run(m0, ["[Cpu]"]).last_msg, "ERROR")
    and run(m0, ["[Help]"]).last_msg == help_text
    and Str.starts_with(run(m0, ["[Reset]"]).last_msg, "RESET")
    and Str.starts_with(run(m0, ["[Quit]"]).last_msg, "FORFEIT")
    and buttons_for(own) == "Buttons: [Hint] [Help] [Reset] [Quit]"
    and Str.starts_with(hinted.last_msg, "HINT")
    and buttons_for(hinted) == "Buttons: [Help] [Reset] [Quit]"
    and buttons_for(over) == "Buttons: [Next] [Reset] [Help] [Quit]"
    and Str.starts_with(run(over, ["[Next]"]).last_msg, "NEXT")
    and Str.starts_with(run(over, ["[Quit]"]).last_msg, "BYE")
}

# Hidden information (second pass): once bidding starts the viewer is
# locked, so no CPU hand can be revealed by switching seats; spectating
# is allowed but `cpu` still refuses to play the human seat for you.
expect {
    started = run(init(7), ["cpu"])
    locked = run(started, ["as p3"])
    spectated = run(started, ["as spectator"])
    others = List.fold(RocList.indices(2), spectated, |acc, _| update(acc, 1, "cpu"))
    back = run(others, ["as p1"])
    Str.starts_with(locked.last_msg, "ERROR: viewer_locked") and locked.viewer == "p1"
    and spectated.viewer == "spectator" and spectated.human == 0
    and others.turn == 0 and Str.starts_with(run(others, ["cpu"]).last_msg, "ERROR: cpu_plays_other_seats")
    and back.viewer == "p1" and !Str.starts_with(run(back, ["bid 0"]).last_msg, "ERROR")
    and snapshot(restore(snapshot(spectated))) == snapshot(spectated)
    and Str.starts_with(run(run(init(7), ["as p2"]), ["as p3"]).last_msg, "ERROR: viewer_locked")
    and run(run(init(7), ["as p2"]), ["as p2"]).viewer == "p2"
}

# No free farming (second pass): hints, mid-match reset and seed-shopping
# all add debt that survives reset and snapshot/restore, every reset or
# seat change re-deals a salted board instead of the peeked one, and the
# debt cap holds under reset spam.
expect {
    hinted = run(init(7), ["as p2", "hint"])
    reset = run(hinted, ["reset"])
    hinted_again = run(reset, ["hint"])
    shopped = run(init(7), ["new 42"])
    reseated = run(init(7), ["seats 3"])
    spammed = List.fold(RocList.indices(500), init(7), |acc, _| update(acc, 1, "reset"))
    hinted.debt == 5 and reset.debt == 30 and reset.attempt == 1 and reset.deck != hinted.deck
    and hinted_again.debt == 35 and hinted_again.hints == 1
    and restore(snapshot(reset)).debt == 30 and restore(snapshot(reset)).attempt == 1
    and shopped.seed == 42 and shopped.debt == 30 and shopped.attempt == 1
    and reseated.attempt == 1 and reseated.debt == 0
    and spammed.debt == max_debt and spammed.attempt == 500
}

# Quit cannot escape a loss (second pass): mid-match quit is a forfeit,
# a recorded loss with every other seat a winner, easing on [Next] and
# surviving snapshot/restore; quitting when over or as a pure spectator
# just ends the session.
expect {
    started = run(init(7), ["cpu"])
    quit = run(started, ["quit"])
    nxt = run(quit, ["[Next]"])
    spectator = run({ ..init(7), viewer: "spectator", human: max_seats }, ["quit"])
    quit.phase == "over" and quit.forfeited == 1 and quit.winners == [1, 2, 3] and quit.debt == 50
    and Str.starts_with(quit.last_msg, "FORFEIT p1 recorded loss")
    and Str.contains(Str.join_with(projection(quit, "p1"), "\n"), "RESULT: YOU LOSE")
    and Str.contains(Str.join_with(projection(quit, "p1"), "\n"), "GRADE: F")
    and nxt.seats == 3 and Str.starts_with(nxt.last_msg, "NEXT eased seats=3")
    and snapshot(restore(snapshot(quit))) == snapshot(quit)
    and run(quit, ["quit"]).last_msg == "BYE oh-hell"
    and spectator.last_msg == "BYE oh-hell" and spectator.phase == "bid"
}

# Junk input (second pass) is a loud ERROR and changes nothing at all:
# same steps, and the snapshot is identical once the message is restored.
expect {
    m = run(init(7), ["cpu"])
    junk = ["", "frobnicate", "bid", "bid 9 9", "hint now", "as p9", "seats 9", "new 0", "play ZZ", "cpu extra", "bid 99"]
    List.all(junk, |line| {
        j = run(m, [line])
        Str.starts_with(j.last_msg, "ERROR") and j.steps == m.steps and snapshot({ ..j, last_msg: m.last_msg }) == snapshot(m)
    })
}

# Snapshot forgery (second pass): unreachable scores, an early "over"
# win, stray winners, a broken bid pattern, moved cards, forged
# debt/attempt/hints/forfeit and a forged last-trick winner are all
# refused; a clean snapshot carries no additive fields (legacy bytes).
expect {
    clean = snapshot(init(7))
    m = play_hand(init(7))
    mid = autoplay(bid_all(deal({ ..init(11), hand_no: 5 }), "1"), 6)
    done = play_match(init(7))
    refused = |model| snapshot(restore(snapshot(model))) == snapshot(init(0))
    !Str.contains(clean, "\"attempt\"") and !Str.contains(clean, "\"debt\"") and !Str.contains(clean, "\"hints\"")
    and !Str.contains(clean, "\"forfeited\"") and !Str.contains(clean, "\"human\"")
    and snapshot(restore(clean)) == clean
    and refused({ ..m, scores: [999, 0, 0, 0] })
    and refused({ ..m, phase: "over", winners: [0] })
    and refused({ ..m, winners: [0] })
    and refused({ ..m, turn: 3 })
    and refused({ ..m, hands: RocList.replace_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    and refused({ ..m, debt: 7 }) and refused({ ..m, attempt: 10000 }) and refused({ ..m, hints: 99 }) and refused({ ..m, forfeited: 1 })
    and refused({ ..mid, last_winner: (mid.last_winner + 1) % 4 })
    and refused({ ..done, winners: [(List.first(done.winners) ?? 0) + 1] })
    and snapshot(restore(snapshot(mid))) == snapshot(mid)
}

# Grade bands S-F are all reachable, a win at five seats escalates to a
# champion handicap, a loss at three seats retries at the floor, and the
# seed wrap never lands on the unrestorable zero.
expect {
    over5 = { ..run(init(7), ["seats 5"]), phase: "over", winners: [0] }
    champion = run(over5, ["next"])
    over3 = { ..run(init(7), ["seats 3"]), phase: "over", winners: [1] }
    floored = run(over3, ["next"])
    wrapped = run({ ..init(7), seed: 1000000006, phase: "over", winners: [0] }, ["next"])
    List.map([290, 200, 199, 160, 120, 80, 40, 39, 0], grade_letter) == ["S", "S", "A", "A", "B", "C", "D", "F", "F"]
    and champion.seats == 5 and champion.debt == 15 and Str.starts_with(champion.last_msg, "NEXT champion handicap")
    and floored.seats == 3 and Str.starts_with(floored.last_msg, "NEXT retry seats=3")
    and run(init(7), ["new 1000000007"]).seed == 1
    and wrapped.seed == 1 and snapshot(restore(snapshot(wrapped))) == snapshot(wrapped)
    and Str.contains(Str.join_with(projection(init(7), "p1"), "\n"), "SCORE: p1=0 debt=0 net=0")
    and Str.contains(Str.join_with(projection(init(7), "p1"), "\n"), "GRADE: -")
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
