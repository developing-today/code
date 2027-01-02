import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import cards.Cards
import kit.Panel
import hidden.HiddenView
import primitives.Cohort

## spades: four-seat partnership Spades with per-viewer hands, bids
## including nil, a committed shuffle and a post-hand reveal journal.
##
## Hidden-information game suite (#21455). Pure and deterministic: the deck
## is shuffled from the match seed and the hand number, never from a clock,
## so the same commands give the same game on every platform.
##
## - Seats `n`, `e`, `s` and `w` play clockwise. `n` and `s` are partners
##   (team `ns`) against `e` and `w` (team `ew`). The deal rotates; the seat
##   left of the dealer bids first and leads the first trick.
## - Each seat bids once, in turn, a number of tricks from 1 to 13 or `nil`
##   (zero). Bids are public as they are made.
## - Players follow suit when they can. Spades are trump: the highest spade
##   takes the trick, otherwise the highest card of the suit led. Spades
##   cannot be led until one has been played, unless the leader holds only
##   spades.
## - A team that takes at least its combined bid scores ten per bid trick
##   and one per overtrick (a bag); a team that falls short loses ten per
##   bid trick. A nil scores 100 if its seat takes no trick and loses 100 if
##   it takes any, and the nil seat's tricks count as bags. Every ten bags
##   cost 100. The match ends when a team reaches the target (500 by
##   default) and is ahead.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; a spectator sees no hand. Other hands appear
##   only as card counts, and records carry no hidden card. A hint's
##   suggestion is redacted from records and from other viewers.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck and every original hand, and checks the
##   deck against the commitment.
## - Arcade layer: the view declares one verbatim `Buttons: [...]` row whose
##   bracketed texts are exact commands valid in the current state (bid and
##   legal-play choices on your turn, `cpu` while waiting, `next` when the
##   match is over). Commands and aliases are case-insensitive, extra
##   arguments are refused, and a refused command changes no game state
##   (not even the step count). A hint costs its team 5 points. The viewer
##   has a home seat: looking at another seat's hand (even via spectator)
##   charges a peek assist to the home team, `cpu` for the home team or a
##   hint counts as an assist, but `cpu` for the opposing seats is free -
##   they are the opposition in solo play. Abandoning or replaying a known
##   deal counts against the final grade, which is also capped by the
##   target tier. `reset` preserves the seed, target, viewer and home;
##   `next` rematches on the next seed, raises the target by 100 when the
##   home team won and eases it by 100 (floor 100) when it lost. GOAL,
##   SCORE, GRADE and dynamic DANGER lines (projected bags included) are
##   always in the view.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    target : U64,
    hand_no : U64,
    deck : List(U64),
    commit : Str,
    hands : List(List(U64)),
    dealt : List(List(U64)),
    bids : List(U64),
    phase : Str,
    turn : U64,
    trick : List(Play),
    last_trick : List(Play),
    last_winner : U64,
    tricks : U64,
    broken : Bool,
    won : List(U64),
    scores : List(I64),
    bags : List(U64),
    winner : U64,
    viewer : Str,
    home : Str,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    assists : List(U64),
    abandons : U64,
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
seat_names = ["n", "e", "s", "w"]

team_names : List(Str)
team_names = ["ns", "ew"]

spade_suit : U64
spade_suit = 2

no_bid : U64
no_bid = 99

default_target : U64
default_target = 500

max_journal : U64
max_journal = 200

## A seed in `1..1000000006`; 0 and multiples of the modulus wrap to 1 so a
## snapshot of any reachable match always restores.
norm_seed : U64 -> U64
norm_seed = |seed| {
    s = seed % 1000000007
    if s == 0 { 1 } else { s }
}

init : U64 -> Model
init = |seed| new_match(norm_seed(seed), default_target, "n")

new_match : U64, U64, Str -> Model
new_match = |seed, target, viewer| {
    blank = { difficulty: "normal",
        seed: seed,
        target: target,
        hand_no: 0,
        deck: [],
        commit: "",
        hands: [[], [], [], []],
        dealt: [[], [], [], []],
        bids: [no_bid, no_bid, no_bid, no_bid],
        phase: "bid",
        turn: 0,
        trick: [],
        last_trick: [],
        last_winner: 0,
        tricks: 0,
        broken: Bool.False,
        won: [0, 0, 0, 0],
        scores: [0, 0],
        bags: [0, 0],
        winner: 2,
        viewer: viewer,
        home: viewer,
        journal: [],
        steps: 0,
        last_msg: "",
        assists: [0, 0],
        abandons: 0,
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -----------------------------------------------------------------

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 11)).deck

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| Blake3.hash_bytes(Str.to_utf8("spades hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## The dealer of a hand rotates clockwise from `n`.
dealer_of : U64 -> U64
dealer_of = |hand_no| (hand_no + 3) % 4

## The seat left of the dealer bids first and leads the first trick.
first_seat : U64 -> U64
first_seat = |hand_no| hand_no % 4

## Deal the next hand: card `k` of the shuffled deck goes to the seat `k`
## places left of the dealer.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    first = first_seat(hand_no)
    hands = List.map(RocList.indices(4), |s| sort_cards(List.map(List.keep_if(RocList.indices(52), |k| (first + k) % 4 == s), |k| List.get(deck, k) ?? 0)))
    commit = commitment(hand_no, deck)
    base = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commit,
        hands: hands,
        dealt: hands,
        bids: [no_bid, no_bid, no_bid, no_bid],
        phase: "bid",
        turn: first,
        trick: [],
        last_trick: [],
        last_winner: 0,
        tricks: 0,
        broken: Bool.False,
        won: [0, 0, 0, 0],
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(dealer_of(hand_no))}, deck commitment ${commit}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} dealer ${seat_name(dealer_of(hand_no))} BID ${seat_name(first)}" }
}

# --- Command dispatch --------------------------------------------------------

## Commands are case-insensitive, so a capitalized button label, the text
## box and a terminal all send the same command; arguments are lowered too
## (cards and `nil` already read either case).
lower_text : Str -> Str
lower_text = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

canonical : Str -> Str
canonical = |command| {
    if command == "view" {
        "as"
    } else if command == "b" {
        "bid"
    } else if command == "p" {
        "play"
    } else if command == "auto" {
        "cpu"
    } else if command == "suggest" {
        "hint"
    } else if command == "rematch" {
        "next"
    } else if command == "restart" {
        "reset"
    } else if command == "?" or command == "commands" {
        "help"
    } else if command == "exit" {
        "quit"
    } else {
        command
    }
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
    cmd = Line.parse_line(raw)
    command = canonical(lower_text(cmd.command))
    args = List.map(cmd.args, lower_text)
    argc = List.len(args)
    arity_ok = if command == "as" or command == "bid" or command == "play" {
        argc == 1
    } else if command == "new" {
        argc >= 1 and argc <= 2
    } else if List.any(["cpu", "hint", "next", "reset", "help", "quit"], |c| c == command) {
        argc == 0
    } else {
        Bool.True
    }
    next = if !arity_ok {
        { ..model, last_msg: "ERROR: extra_arguments - nothing changed; ${command} takes ${if command == "new" { "new <seed> [target]" } else if argc == 0 { "one argument" } else { "no arguments" }}, or use the Buttons row" }
    } else match command {
        "" => { ..model, last_msg: "NOTICE: empty command - nothing changed; the Buttons row lists commands valid now, or type help" }
        "as" => handle_as(model, arg(args, 0))
        "bid" => handle_bid(model, arg(args, 0))
        "play" => handle_play(model, arg(args, 0))
        "new" => handle_new(model, args)
        "cpu" => handle_cpu(model)
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "reset" => handle_reset(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE spades - state is kept; reset restarts this setup, next rematches after a finished match" }
        _ => { ..model, last_msg: "ERROR: unknown_command - nothing changed; type help or use the Buttons row (as/bid/play/cpu/hint/next/reset/new/help/quit)" }
    }
    if Str.starts_with(next.last_msg, "ERROR:") or Str.starts_with(next.last_msg, "NOTICE:") { { ..next, steps: model.steps } } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as n|e|s|w|spectator (viewing another seat = peek assist for your home team) | bid nil|1-13 (b) | play <card> (p) | cpu (auto; free for opposing seats) | hint (suggest, -5 pts) | next (rematch, after over; target +100 on a home win, -100 on a loss) | reset (restart, same seed/target) | new <seed> [target] | help | quit. No extra arguments. Cards rank+suit: 2C, 10D/TD, QS, AH. Buttons row = exact commands valid now"

## Viewing another seat's hand is a peek: it charges an assist to the home
## team, even routed through spectator, so solo play cannot scout the
## opposing (or partner) hands for free. Returning home or spectating is
## free, and after the match every hand is revealed anyway.
handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(seat_names, |n| n == who) or who == "spectator" {
        target = seat_index(who)
        home_seat = seat_index(model.home)
        peek = target < 4 and home_seat < 4 and target != home_seat and model.viewer != who and model.phase != "over"
        charged = if peek { bump_assist(model, home_seat) } else { model }
        { ..charged, viewer: who, last_msg: "VIEWER ${who} - you see only ${who}'s hand; turn is ${seat_name(model.turn)} (${model.phase})${if peek { " (peek: assist charged to ${team_name(home_seat % 2)}; cpu moves other seats without peeking)" } else { "" }}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer - viewer unchanged (${model.viewer}); use as n, as e, as s, as w or as spectator" }
    }
}

## A match has really started once a bid, card, score or later hand exists;
## abandoning it then counts against the grade, so resetting a losing match
## cannot farm a clean record. Steps, assists and abandons always carry
## over; the journal starts fresh, so a same-seed reset never republishes
## the previous attempt's revealed hands.
match_started : Model -> Bool
match_started = |model| model.hand_no > 1 or model.phase != "bid" or model.tricks > 0 or List.any(model.bids, |b| b != no_bid) or List.any(model.scores, |s| s != 0)

carry_over : Model, Model, Bool -> Model
carry_over = |old, fresh, abandoned| {
    ..fresh,
    steps: old.steps,
    assists: old.assists,
    abandons: old.abandons + (if abandoned { 1 } else { 0 }),
    home: if (old.phase == "over" or !match_started(old)) and acting_seat(old) < 4 { old.viewer } else { old.home },
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = RocText.digits_u64_or(arg(args, 0), 12, 0)
    target = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { default_target }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed - nothing changed; use new <seed> [target] with a seed of 1 or more, e.g. new 7 500" }
    } else if target < 10 or target > 2000 {
        { ..model, last_msg: "ERROR: invalid_target - nothing changed; target must be 10 to 2000 (500 default, low targets cap the grade)" }
    } else {
        abandoned = match_started(model) and (model.phase != "over" or norm_seed(seed) == model.seed)
        fresh = carry_over(model, new_match(norm_seed(seed), target, model.viewer), abandoned)
        logged = log(fresh, if abandoned { "new match started; previous match abandoned" } else { "new match started" })
        { ..logged, last_msg: "NEW match target=${U64.to_str(target)} abandons=${U64.to_str(logged.abandons)} ${fresh.last_msg}" }
    }
}

## Restart the exact same setup (seed, target, viewer). Replaying a finished
## match on its known deal, or abandoning one in progress, counts as an
## abandon for grading; an untouched deal resets for free.
handle_reset : Model -> Model
handle_reset = |model| {
    abandoned = model.phase == "over" or match_started(model)
    fresh = carry_over(model, new_match(model.seed, model.target, model.viewer), abandoned)
    logged = log(fresh, "reset match; same setup replayed")
    { ..logged, last_msg: "RESET same seed/target/viewer preserved; abandons=${U64.to_str(logged.abandons)}. ${fresh.last_msg}" }
}

## Count a cpu/hint assist for the acting seat's team.
bump_assist : Model, U64 -> Model
bump_assist = |model, seat| {
    team = seat % 2
    { ..model, assists: RocList.replace_at(model.assists, team, at(model.assists, team) + 1) }
}

## Estimated tricks: spades and side aces/kings. Never nil by CPU.
cpu_bid : Model, U64 -> U64
cpu_bid = |model, seat| {
    points = List.fold(hand_of(model, seat), 0, |acc, c| acc + (if suit(c) == spade_suit and rank(c) >= 9 { 2 } else if rank(c) == 12 { 2 } else if rank(c) == 11 { 1 } else if suit(c) == spade_suit { 1 } else { 0 }))
    est = (points + 1) / 2
    if est < 1 { 1 } else if est > 13 { 13 } else { est }
}

## CPU card: duck when its side has its contract (or it bid nil), else the
## cheapest current winner, else shed low; lead high when hunting tricks.
cpu_card : Model, U64 -> U64
cpu_card = |model, seat| {
    legal = legal_cards(model, seat)
    low = List.fold(legal, 52, |acc, c| if acc == 52 or rank(c) < rank(acc) { c } else { acc })
    high = List.fold(legal, 52, |acc, c| if acc == 52 or rank(c) > rank(acc) { c } else { acc })
    partner = (seat + 2) % 4
    contract = at(model.bids, seat) + at(model.bids, partner)
    taken = at(model.won, seat) + at(model.won, partner)
    duck = at(model.bids, seat) == 0 or taken >= contract
    winners = List.keep_if(legal, |c| trick_winner(List.append(model.trick, { seat: seat, card: c })).seat == seat)
    ## Cheapest winner prefers a side-suit winner over spending a trump.
    cheap_win = List.fold(winners, 52, |acc, c| if acc == 52 or (suit(c) != spade_suit and suit(acc) == spade_suit) or (suit(c) == suit(acc) and rank(c) < rank(acc)) { c } else { acc })
    partner_winning = !List.is_empty(model.trick) and trick_winner(model.trick).seat == partner
    ## Ducking (nil, contract made, partner winning) sheds the highest card
    ## that does not take the trick - never a low trump that steals it and
    ## fails a nil - and only wins when every legal card wins.
    non_winners = List.keep_if(legal, |c| !List.is_empty(model.trick) and trick_winner(List.append(model.trick, { seat: seat, card: c })).seat != seat)
    shed = List.fold(non_winners, 52, |acc, c| if acc == 52 or rank(c) > rank(acc) { c } else { acc })
    side = List.keep_if(legal, |c| suit(c) != spade_suit)
    lead_high = List.fold(side, 52, |acc, c| if acc == 52 or rank(c) > rank(acc) { c } else { acc })
    lead_low = List.fold(side, 52, |acc, c| if acc == 52 or rank(c) < rank(acc) { c } else { acc })
    if List.is_empty(model.trick) {
        if duck {
            if lead_low != 52 { lead_low } else { low }
        } else if lead_high != 52 {
            lead_high
        } else {
            high
        }
    } else if duck or partner_winning {
        if shed != 52 { shed } else { low }
    } else if cheap_win != 52 {
        cheap_win
    } else {
        low
    }
}

## Play the current seat by CPU, so one human can play solo (partner and
## both opponents via `cpu`). Viewer is restored. Cpu for the home team
## (your seat or partner) counts as an assist, so cpu-mashing your own
## team to a win grades low; cpu for the opposing seats is free, since
## they are the opposition. A spectator cpu-mashing charges the acting
## team. The journal names only the seat, never a card before it is played.
handle_cpu : Model -> Model
handle_cpu = |model| {
    if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over - ${team_name(model.winner)} already won; next rematches on a new seed, reset replays this setup" }
    } else {
        seat = model.turn
        home_seat = seat_index(model.home)
        assisted = if acting_seat(model) >= 4 or (home_seat < 4 and seat % 2 == home_seat % 2) { bump_assist(model, seat) } else { model }
        acting = { ..assisted, viewer: seat_name(seat) }
        result = if model.phase == "bid" { handle_bid(acting, U64.to_str(cpu_bid(model, seat))) } else { handle_play(acting, card_name(cpu_card(model, seat))) }
        logged = log(result, "cpu acted for ${seat_name(seat)}")
        { ..logged, viewer: model.viewer, last_msg: "CPU ${result.last_msg}" }
    }
}

## A hint is advice for the seat on turn only, costs its team 5 points and
## counts as an assist; asking again before acting is free (same advice).
## The suggestion itself stays out of the journal and records.
handle_hint : Model -> Model
handle_hint = |model| {
    seat = acting_seat(model)
    if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over - no hint needed; next rematches, reset replays this setup" }
    } else if seat >= 4 {
        { ..model, last_msg: "ERROR: spectator_cannot_act - hints are for the seat on turn (${seat_name(model.turn)}); use as ${seat_name(model.turn)} or cpu" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: hint_only_on_your_turn - it is ${seat_name(model.turn)}'s turn; cpu moves that seat, or as ${seat_name(model.turn)} views it (no charge)" }
    } else if Str.starts_with(model.last_msg, "HINT ") {
        if Str.contains(model.last_msg, "already shown") { model } else { { ..model, last_msg: "${model.last_msg} (already shown; no extra charge)" } }
    } else {
        team = seat % 2
        charged = bump_assist({ ..model, scores: RocList.replace_at(model.scores, team, (List.get(model.scores, team) ?? 0) - 5) }, seat)
        logged = log(charged, "hint used by ${seat_name(seat)}; ${team_name(team)} -5")
        if model.phase == "bid" {
            { ..logged, last_msg: "HINT bid ${U64.to_str(cpu_bid(model, seat))} (nil pays 100 only if you take nothing; -5 ${team_name(team)})" }
        } else {
            { ..logged, last_msg: "HINT play ${card_name(cpu_card(model, seat))} (-5 ${team_name(team)})" }
        }
    }
}

## Rematch after a finished match: next seed, same viewer/home, and the
## target escalates by 100 (to 2000) when the home team won and eases by
## 100 (floor 100) when it lost, so a winning run gets harder instead of
## farming the same short match and a losing run gets a reachable retry
## on a fresh deal (never the memorised one).
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        { ..model, last_msg: "ERROR: match_in_progress - next is only after a team reaches ${U64.to_str(model.target)} and is ahead (now ${scores_text(model.scores, model.bags)}); reset restarts this setup instead" }
    } else {
        home_seat = seat_index(model.home)
        home_won = home_seat < 4 and home_seat % 2 == model.winner
        home_lost = home_seat < 4 and home_seat % 2 != model.winner
        target = if home_won and model.target + 100 <= 2000 { model.target + 100 } else if home_lost and model.target > 100 { model.target - 100 } else { model.target }
        fresh = carry_over(model, new_match(norm_seed(model.seed + 1), target, model.viewer), Bool.False)
        logged = log(fresh, "rematch started; target ${U64.to_str(target)}")
        { ..logged, last_msg: "NEXT match target=${U64.to_str(target)}${if target > model.target { " (escalated: your team won)" } else if target < model.target { " (eased: your team lost, fresh deal)" } else { "" }} ${fresh.last_msg}" }
    }
}

## The seat the viewer acts for, or 4 for a spectator.
acting_seat : Model -> U64
acting_seat = |model| seat_index(model.viewer)

## `nil` or `0` is 0; 1 to 13 is itself; anything else is `no_bid`.
parse_bid : Str -> U64
parse_bid = |text| {
    if text == "nil" or text == "NIL" or text == "0" {
        0
    } else {
        n = RocText.digits_u64_or(text, 12, no_bid)
        if n >= 1 and n <= 13 { n } else { no_bid }
    }
}

bid_word : U64 -> Str
bid_word = |bid| if bid == 0 { "nil" } else if bid == no_bid { "-" } else { U64.to_str(bid) }

handle_bid : Model, Str -> Model
handle_bid = |model, text| {
    seat = acting_seat(model)
    bid = parse_bid(text)
    if seat >= 4 {
        { ..model, last_msg: "ERROR: spectator_cannot_act - spectators see no hand and cannot bid; use as ${seat_name(model.turn)} to bid for the seat on turn, or cpu" }
    } else if model.phase != "bid" {
        { ..model, last_msg: "ERROR: not_bidding - phase is ${model.phase}; bids are already ${Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${bid_word(at(model.bids, s))}"), " ")}" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn - ${seat_name(model.turn)} bids now, you are ${seat_name(seat)}; cpu bids that seat or as ${seat_name(model.turn)} switches viewer" }
    } else if bid == no_bid {
        { ..model, last_msg: "ERROR: invalid_bid - no bid recorded; bid nil (take no tricks, +/-100) or a number 1 to 13, e.g. bid 3" }
    } else {
        bids = RocList.replace_at(model.bids, seat, bid)
        after = log({ ..model, bids: bids, turn: (seat + 1) % 4 }, "${seat_name(seat)} bids ${bid_word(bid)}")
        if List.all(bids, |b| b != no_bid) {
            first = first_seat(model.hand_no)
            { ..after, phase: "play", turn: first, last_msg: "BID ${seat_name(seat)} ${bid_word(bid)} PLAY ${seat_name(first)} leads" }
        } else {
            { ..after, last_msg: "BID ${seat_name(seat)} ${bid_word(bid)} NEXT ${seat_name(after.turn)}" }
        }
    }
}

# --- Play ----------------------------------------------------------------------

## Why `seat` may not play `card` now, or `""`.
illegal : Model, U64, U64 -> Str
illegal = |model, seat, card| {
    hand = hand_of(model, seat)
    if !List.contains(hand, card) {
        "not_in_hand"
    } else {
        match List.first(model.trick) {
            Err(_) =>
                if suit(card) == spade_suit and !model.broken and List.any(hand, |c| suit(c) != spade_suit) {
                    "spades_not_broken"
                } else {
                    ""
                }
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

## Why a play was refused, in public terms only: the led suit is on the
## table, and no card from any hand is named here.
illegal_explanation : Model, Str -> Str
illegal_explanation = |model, problem| {
    if problem == "must_follow_suit" {
        lead = List.first(model.trick) ?? { seat: 0, card: 0 }
        "you still hold ${suit_name(suit(lead.card))}, the suit led, so you must follow it"
    } else if problem == "spades_not_broken" {
        "spades cannot be led until a spade has been played, unless you hold only spades"
    } else {
        "that card is not in your hand"
    }
}

handle_play : Model, Str -> Model
handle_play = |model, text| {
    card = parse_card(text)
    seat = acting_seat(model)
    if seat >= 4 {
        { ..model, last_msg: "ERROR: spectator_cannot_act - spectators see no hand and cannot play; use as ${seat_name(model.turn)} to play for the seat on turn, or cpu" }
    } else if model.phase != "play" {
        { ..model, last_msg: "ERROR: not_playing - phase is ${model.phase}; ${if model.phase == "bid" { "finish bidding first (turn ${seat_name(model.turn)})" } else { "next rematches, reset replays this setup" }}" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn - ${seat_name(model.turn)} plays now, you are ${seat_name(seat)}; cpu plays that seat or as ${seat_name(model.turn)} switches viewer" }
    } else if card >= 52 {
        { ..model, last_msg: "ERROR: invalid_card - nothing played; cards are rank+suit like 2C, 10D/TD, QS, AH, and your legal cards are listed in your view" }
    } else {
        problem = illegal(model, seat, card)
        if problem != "" {
            { ..model, last_msg: "ERROR: ${problem} - ${illegal_explanation(model, problem)}; nothing played, your legal cards are listed in your view" }
        } else {
            played = {
                ..model,
                hands: RocList.replace_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
                trick: List.append(model.trick, { seat: seat, card: card }),
                broken: model.broken or suit(card) == spade_suit,
                turn: (seat + 1) % 4,
                last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)}",
            }
            if List.len(played.trick) == 4 { finish_trick(played) } else { played }
        }
    }
}

## The play that takes a trick: the highest spade, or else the highest card
## of the suit led.
trick_winner : List(Play) -> Play
trick_winner = |trick| {
    lead = List.first(trick) ?? { seat: 0, card: 0 }
    List.fold(trick, lead, |acc, p| {
        acc_trump = suit(acc.card) == spade_suit
        p_trump = suit(p.card) == spade_suit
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
    winner = trick_winner(model.trick).seat
    shown = Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")
    tricks = model.tricks + 1
    won = RocList.replace_at(model.won, winner, at(model.won, winner) + 1)
    after = log(
        { ..model, trick: [], last_trick: model.trick, last_winner: winner, tricks: tricks, won: won, turn: winner, last_msg: "TRICK ${U64.to_str(tricks)} ${seat_name(winner)}" },
        "trick ${U64.to_str(tricks)}: ${shown}; ${seat_name(winner)} takes it",
    )
    if tricks == 13 { end_hand(after) } else { after }
}

# --- Scoring -------------------------------------------------------------------

TeamResult : { delta : I64, bags : U64, penalty : Bool, note : Str }

## One team's score for a hand from its bids, its tricks and the bags it
## carried in.
team_result : List(U64), List(U64), U64, U64 -> TeamResult
team_result = |bids, won, team, bags_before| {
    seats = [team, team + 2]
    bidders = List.keep_if(seats, |s| at(bids, s) != 0)
    nils = List.keep_if(seats, |s| at(bids, s) == 0)
    contract = List.fold(bidders, 0, |acc, s| acc + at(bids, s))
    made = List.fold(bidders, 0, |acc, s| acc + at(won, s))
    nil_tricks = List.fold(nils, 0, |acc, s| acc + at(won, s))
    over = if contract > 0 and made >= contract { made - contract } else { 0 }
    contract_points = contract.to_i64_wrap() * 10
    base = if contract == 0 { contract_points } else if made >= contract { contract_points + over.to_i64_wrap() } else { 0 - contract_points }
    nil_points = List.fold(nils, base, |acc, s| if at(won, s) == 0 { acc + 100 } else { acc - 100 })
    bags = bags_before + over + nil_tricks
    ## Every full ten bags costs 100, repeatedly: a failed nil plus a big
    ## overtrick haul can cross two thresholds in one hand.
    penalties = bags / 10
    penalty = penalties > 0
    contract_note = if contract == 0 { "no contract" } else if made >= contract { "made ${U64.to_str(made)}/${U64.to_str(contract)}" } else { "set ${U64.to_str(made)}/${U64.to_str(contract)}" }
    nil_notes = List.map(nils, |s| if at(won, s) == 0 { ", ${seat_name(s)} nil made" } else { ", ${seat_name(s)} nil failed" })
    penalty_note = if penalty { ", ${U64.to_str(penalties * 10)} bags -${U64.to_str(penalties * 100)}" } else { "" }
    {
        delta: nil_points - penalties.to_i64_wrap() * 100,
        bags: bags % 10,
        penalty: penalty,
        note: "${team_name(team)} ${contract_note}${Str.join_with(nil_notes, "")}${penalty_note}",
    }
}

## The best grade a target tier can earn, so a farmed 10-point match can
## never grade like a full 500-point one.
grade_cap : U64 -> U64
grade_cap = |target| if target < 100 { 59 } else if target < 250 { 74 } else if target < 500 { 89 } else { 100 }

winner_margin : Model -> I64
winner_margin = |model| {
    if model.winner < 2 {
        (List.get(model.scores, model.winner) ?? 0) - (List.get(model.scores, 1 - model.winner) ?? 0)
    } else {
        0
    }
}

## Grade for a finished match: margin, hands taken, the winning team's
## cpu/hint assists, abandoned matches and leftover bags all count.
grade_score : Model -> U64
grade_score = |model| {
    if model.phase != "over" or model.winner >= 2 {
        0
    } else {
        margin = winner_margin(model)
        margin_penalty = if margin < 20 { 15 } else if margin < 50 { 8 } else { 0 }
        hands_penalty = if model.hand_no > 8 { (model.hand_no - 8) * 2 } else { 0 }
        assist_penalty = if at(model.assists, model.winner) > 40 { 40 } else { at(model.assists, model.winner) }
        abandon_penalty = if model.abandons * 10 > 30 { 30 } else { model.abandons * 10 }
        penalties = margin_penalty + (if hands_penalty > 20 { 20 } else { hands_penalty }) + assist_penalty + abandon_penalty + at(model.bags, model.winner)
        raw = if penalties >= 100 { 0 } else { 100 - penalties }
        cap = grade_cap(model.target)
        if raw > cap { cap } else { raw }
    }
}

grade_letter : U64 -> Str
grade_letter = |score| if score >= 95 { "S" } else if score >= 85 { "A" } else if score >= 75 { "B" } else if score >= 65 { "C" } else if score >= 50 { "D" } else { "F" }

grade_text : Model -> Str
grade_text = |model| {
    if model.phase == "over" and model.winner < 2 {
        "GRADE: ${grade_letter(grade_score(model))} (${U64.to_str(grade_score(model))}/100, ${team_name(model.winner)} margin ${I64.to_str(winner_margin(model))}, assists ns=${U64.to_str(at(model.assists, 0))} ew=${U64.to_str(at(model.assists, 1))}, abandons=${U64.to_str(model.abandons)}, target cap ${U64.to_str(grade_cap(model.target))})"
    } else {
        "GRADE: pending - win by a margin at target ${U64.to_str(model.target)} (cap ${U64.to_str(grade_cap(model.target))}); cpu/hint assists and abandons lower it"
    }
}

## Score the hand, reveal it, and deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    results = List.map([0, 1], |t| team_result(model.bids, model.won, t, at(model.bags, t)))
    scores = List.map([0, 1], |t| (List.get(model.scores, t) ?? 0) + ((List.get(results, t) ?? empty_result).delta))
    bags = List.map(results, |r| r.bags)
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    dealt_lines = List.map(RocList.indices(4), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}")
    revealed = List.fold(
        List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], dealt_lines),
        model,
        |acc, line| log(acc, line),
    )
    notes = Str.join_with(List.map(results, |r| r.note), "; ")
    score_text = scores_text(scores, bags)
    scored = log({ ..revealed, scores: scores, bags: bags }, "hand ${hand}: ${notes}; scores ${score_text}")
    ns = List.get(scores, 0) ?? 0
    ew = List.get(scores, 1) ?? 0
    goal = model.target.to_i64_wrap()
    if (ns >= goal or ew >= goal) and ns != ew {
        team = if ns > ew { 0 } else { 1 }
        finished = { ..scored, phase: "over", winner: team }
        over = log(finished, "match over, ${team_name(team)} won; ${grade_text(finished)}")
        { ..over, last_msg: "OVER ${team_name(team)} won ${score_text} commitment ${check}. ${grade_text(finished)}. next rematches (target escalates if your team won), reset replays this setup" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}. ${next.last_msg}" }
    }
}

empty_result : TeamResult
empty_result = { delta: 0, bags: 0, penalty: Bool.False, note: "" }

scores_text : List(I64), List(U64) -> Str
scores_text = |scores, bags| Str.join_with(List.map([0, 1], |t| "${team_name(t)}=${I64.to_str(List.get(scores, t) ?? 0)} bags=${U64.to_str(at(bags, t))}"), " ")

# --- Projection ----------------------------------------------------------------

## The one declared button row. Every bracketed text is an exact command
## that is valid right now for this viewer, so a button deck, the text box
## and a terminal all send the same thing: bid choices or legal plays on
## your turn, cpu/viewer switches while waiting, rematch when over.
buttons_line : Model, Str -> Str
buttons_line = |model, viewer| {
    idx = seat_index(viewer)
    if model.phase == "over" {
        "Buttons: [next] [reset] [help]"
    } else if idx == model.turn and model.phase == "bid" {
        "Buttons: [bid nil] [bid 1] [bid 2] [bid 3] [bid 4] [bid 5] [bid 6] [bid 7] [bid 8] [bid 9] [bid 10] [bid 11] [bid 12] [bid 13] [hint] [cpu] [help] [reset]"
    } else if idx == model.turn and model.phase == "play" {
        plays = Str.join_with(List.map(legal_cards(model, idx), |c| "[play ${card_name(c)}]"), " ")
        "Buttons: ${plays} [hint] [cpu] [help] [reset]"
    } else if idx >= 4 {
        "Buttons: [cpu] [as n] [as e] [as s] [as w] [as spectator] [help] [reset]"
    } else if viewer != model.home {
        "Buttons: [cpu] [as ${model.home}] [as spectator] [help] [reset]"
    } else {
        "Buttons: [cpu] [as spectator] [help] [reset]"
    }
}

## Live danger, computed from public facts only: bags near the -100 line, a
## nil alive or already failed, a contract set or needing every trick, and
## a team at match point. Pressure escalates as hands pile up.
danger_lines : Model -> List(Str)
danger_lines = |model| {
    projected = |t| {
        contract = List.fold(List.keep_if([t, t + 2], |s| at(model.bids, s) != 0), 0, |a, s| a + at(model.bids, s))
        made = List.fold(List.keep_if([t, t + 2], |s| at(model.bids, s) != 0), 0, |a, s| a + at(model.won, s))
        nil_tricks = List.fold(List.keep_if([t, t + 2], |s| at(model.bids, s) == 0), 0, |a, s| a + at(model.won, s))
        over = if model.phase == "play" and contract > 0 and made > contract { made - contract } else { 0 }
        at(model.bags, t) + over + (if model.phase == "play" { nil_tricks } else { 0 })
    }
    bag_lines = List.map(List.keep_if([0, 1], |t| projected(t) >= 8), |t| if projected(t) >= 10 { "DANGER ${team_name(t)} bags projected ${U64.to_str(projected(t))}/10: the -100 bag penalty is locked in" } else { "DANGER ${team_name(t)} bags ${U64.to_str(projected(t))}/10: ${U64.to_str(10 - projected(t))} more bag(s) cost 100" })
    nil_lines = List.fold(RocList.indices(4), [], |acc, s| {
        if at(model.bids, s) != 0 or model.phase == "bid" {
            acc
        } else if at(model.won, s) > 0 {
            List.append(acc, "DANGER ${seat_name(s)} nil failed: -100 locked and its tricks count as bags")
        } else if model.phase == "play" and model.tricks >= 9 and model.tricks < 13 {
            List.append(acc, "DANGER ${seat_name(s)} nil alive: ${U64.to_str(13 - model.tricks)} trick(s) left, taking one costs 100")
        } else {
            acc
        }
    })
    contract_lines = if model.phase != "play" or model.tricks > 13 {
        []
    } else {
        List.fold([0, 1], [], |acc, t| {
            contract = List.fold(List.keep_if([t, t + 2], |s| at(model.bids, s) != 0), 0, |a, s| a + at(model.bids, s))
            made = List.fold(List.keep_if([t, t + 2], |s| at(model.bids, s) != 0), 0, |a, s| a + at(model.won, s))
            remaining = 13 - model.tricks
            if contract == 0 or made >= contract {
                acc
            } else if contract - made > remaining {
                List.append(acc, "DANGER ${team_name(t)} set locked: needs ${U64.to_str(contract - made)} of ${U64.to_str(remaining)} remaining trick(s) for ${U64.to_str(contract)}")
            } else if contract - made == remaining {
                List.append(acc, "DANGER ${team_name(t)} must win every remaining trick (${U64.to_str(remaining)}) to make ${U64.to_str(contract)}")
            } else {
                acc
            }
        })
    }
    match_lines = List.map(
        List.keep_if([0, 1], |t| model.phase != "over" and (List.get(model.scores, t) ?? 0) >= model.target.to_i64_wrap() - 100 and (List.get(model.scores, t) ?? 0) > (List.get(model.scores, 1 - t) ?? 0)),
        |t| "DANGER ${team_name(t)} match point: ${I64.to_str(List.get(model.scores, t) ?? 0)}/${U64.to_str(model.target)} and ahead",
    )
    pressure = if model.phase != "over" and model.hand_no >= 6 {
        ["pressure: hand ${U64.to_str(model.hand_no)} - bags, nils and set contracts decide it now, and extra hands lower the grade"]
    } else {
        []
    }
    List.concat(List.concat(List.concat(bag_lines, nil_lines), contract_lines), List.concat(match_lines, pressure))
}

## The message one viewer may see. A hint suggestion names a card (or bid
## intention) from the hinting seat's hand, so every other viewer - and
## records - sees only that a hint was used.
display_msg : Model -> Str
display_msg = |model| {
    if Str.starts_with(model.last_msg, "HINT ") and seat_index(model.viewer) != model.turn {
        "HINT used by ${seat_name(model.turn)} (suggestion hidden from ${model.viewer})"
    } else {
        model.last_msg
    }
}

records_msg : Model -> Str
records_msg = |model| {
    if Str.starts_with(model.last_msg, "HINT ") {
        "HINT used by ${seat_name(model.turn)} (suggestion hidden in records)"
    } else {
        model.last_msg
    }
}

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    projected = if List.len(model.hands) == 4 { HiddenView.own_only(idx, model.hands) } else { HiddenView.concealed(model.hands) }
    row = |s| List.get(projected, s) ?? Redacted(0)
    counts = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(HiddenView.hand_len(row(s)))}"), " ")
    bids = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${bid_word(at(model.bids, s))}"), " ")
    won = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(at(model.won, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    last = if List.is_empty(model.last_trick) {
        []
    } else {
        ["last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"]
    }
    public = List.concat(
        List.concat(
            [buttons_line(model, viewer), "SCORE: ${scores_text(model.scores, model.bags)}", "GOAL: first to ${U64.to_str(model.target)} and ahead; every 10 bags -100, nil +/-100, hint -5; home ${model.home}", grade_text(model), "assists: ns=${U64.to_str(at(model.assists, 0))} ew=${U64.to_str(at(model.assists, 1))} abandons=${U64.to_str(model.abandons)} (home-team cpu/hint/peeks lower its grade; opposing cpu is free)", "bids: ${bids}", "tricks won: ${won}", "cards held: ${counts}", "trick: ${trick}"],
            danger_lines(model),
        ),
        last,
    )
    if idx >= 4 or !HiddenView.is_visible(row(idx)) {
        public
    } else {
        hand = HiddenView.visible_cards(row(idx))
        own = List.map([2, 3, 1, 0], |st| {
            cards = List.keep_if(hand, |c| suit(c) == st)
            "${suit_name(st)}: ${Str.join_with(List.map(cards, rank_name), " ")}"
        })
        partner = "partner: ${seat_name((idx + 2) % 4)}"
        prompt = if model.turn != idx {
            []
        } else if model.phase == "bid" {
            ["your bid: 1 to 13 or nil"]
        } else if model.phase == "play" {
            ["your turn, legal: ${deck_text(legal_cards(model, idx))}"]
        } else {
            []
        }
        List.concat(List.concat(List.append(own, partner), prompt), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = match model.phase {
        "bid" => "turn=${seat_name(model.turn)} bidding"
        "play" => "turn=${seat_name(model.turn)} trick=${U64.to_str(model.tricks + 1)} spades=${if model.broken { "broken" } else { "closed" }}"
        _ => "winner=${team_name(model.winner)}"
    }
    "SPADES viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} dealer=${seat_name(dealer_of(model.hand_no))} phase=${model.phase} ${state} target=${U64.to_str(model.target)}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title: "Spades", app_id: "spades", viewer: model.viewer, message: display_msg(model), table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), display_msg(model))

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: counts, bids, tricks, scores, the open
## trick, the commitment and the journal, whose reveals come after the hand
## ends. A hint suggestion is redacted here.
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
    { key: "app_id", value: RocJson.String("spades") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "home", value: RocJson.String(model.home) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(4), |s| num(List.len(hand_of(model, s))))) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, |b| RocJson.String(bid_word(b)))) },
    { key: "tricks_won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "bags", value: RocJson.Array(List.map(model.bags, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "target", value: num(model.target) },
    { key: "assists", value: RocJson.Array(List.map(model.assists, num)) },
    { key: "abandons", value: num(model.abandons) },
    { key: "grade", value: RocJson.String(if model.phase == "over" { grade_letter(grade_score(model)) } else { "pending" }) },
    { key: "last_msg", value: RocJson.String(records_msg(model)) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("spades") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(team_names) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { team_name(model.winner) } else { "in_progress" }) },
            { key: "grade", value: RocJson.String(if model.phase == "over" { grade_letter(grade_score(model)) } else { "pending" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

cards_json : List(List(U64)) -> RocJson
cards_json = |lists| RocJson.Array(List.map(lists, |cards| RocJson.String(deck_text(cards))))

plays_text : List(Play) -> Str
plays_text = |plays| Str.join_with(List.map(plays, |p| "${seat_name(p.seat)}:${card_name(p.card)}"), " ")

## Assist/abandon keys are written only once they are nonzero and the home
## key only when it differs from the viewer, so an idle snapshot is
## byte-identical to the legacy format and a legacy snapshot (without
## those keys) restores with zero assists/abandons and home = viewer.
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
    arcade = if at(model.assists, 0) == 0 and at(model.assists, 1) == 0 and model.abandons == 0 {
        []
    } else {
        [
            { key: "assists", value: RocJson.Array(List.map(model.assists, num)) },
            { key: "abandons", value: num(model.abandons) },
        ]
    }
    home_key = if model.home == model.viewer { [] } else { [{ key: "home", value: RocJson.String(model.home) }] }
    RocJson.encode_or(RocJson.Object(List.concat([
    { key: "v", value: RocJson.String("SPADES1") },
    { key: "seed", value: num(model.seed) },
    { key: "target", value: num(model.target) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "hands", value: cards_json(model.hands) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, num)) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: num(model.turn) },
    { key: "trick", value: RocJson.String(plays_text(model.trick)) },
    { key: "last_trick", value: RocJson.String(plays_text(model.last_trick)) },
    { key: "last_winner", value: num(model.last_winner) },
    { key: "tricks", value: num(model.tricks) },
    { key: "broken", value: RocJson.Bool(model.broken) },
    { key: "won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.String(I64.to_str(s)))) },
    { key: "bags", value: RocJson.Array(List.map(model.bags, num)) },
    { key: "winner", value: num(model.winner) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    ], List.concat(arcade, home_key))), "{}")
}

snapshot_rejected : U64 -> Model
snapshot_rejected = |_ignored| {
    fresh = init(0)
    { ..fresh, last_msg: "ERROR: snapshot_rejected - stored state was inconsistent with the dealt hands or unreachable, so a fresh match was dealt instead; type help for commands" }
}

play_at : List(Play), U64 -> Play
play_at = |plays, idx| List.get(plays, idx) ?? { seat: 0, card: 0 }

plays_consecutive : List(Play) -> Bool
plays_consecutive = |plays| List.is_empty(plays) or List.all(RocList.indices(List.len(plays)), |i| (play_at(plays, i)).seat == (play_at(plays, 0).seat + i) % 4)

## A trick line at a known position in the match: the journal is a suffix
## of the whole match (the cap drops the oldest lines), so the trick lines
## present are the last ones played and each one's hand and trick number
## follow from how many there are. The line must be exactly the line that
## trick produced - four consecutive seats, each card dealt to that seat
## in that hand, the stated winner the trick's winner, no extra text - so
## a line from a finished hand may name cards that happen to be held again
## in the current hand without being a leak, while a forged line dressing
## the current hands up as an old trick fails the dealt-to check for that
## old hand, and a current-hand line may name no card still held.
trick_line_ok : Str, U64, U64, U64, List(U64) -> Bool
trick_line_ok = |line, global_idx, seed, hand_no, held| {
    trick_hand = global_idx / 13 + 1
    trick_no = global_idx % 13 + 1
    parts = Str.split_on(line, " ")
    token = |i| List.get(parts, i) ?? ""
    card_token = |i| List.first(Str.split_on(token(i), ",")) ?? ""
    plays = [
        { seat: seat_index(token(2)), card: parse_card(card_token(3)) },
        { seat: seat_index(token(4)), card: parse_card(card_token(5)) },
        { seat: seat_index(token(6)), card: parse_card(card_token(7)) },
        { seat: seat_index(token(8)), card: parse_card(List.first(Str.split_on(token(9), ";")) ?? "") },
    ]
    stated = RocText.digits_u64_or(List.first(Str.split_on(token(1), ":")) ?? "", 12, 9999)
    winner = seat_index(token(10))
    deck = shuffled(seed, trick_hand)
    first = first_seat(trick_hand)
    dealt_hands = List.map(RocList.indices(4), |s| List.map(List.keep_if(RocList.indices(52), |k| (first + k) % 4 == s), |k| List.get(deck, k) ?? 0))
    shown = if List.all(plays, |p| p.seat < 4 and p.card < 52) { Str.join_with(List.map(plays, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") } else { "" }
    List.len(parts) == 13
    and token(0) == "trick"
    and stated == trick_no
    and trick_hand <= hand_no
    and plays_consecutive(plays)
    and (trick_no != 1 or (play_at(plays, 0)).seat == first)
    and List.all(plays, |p| p.seat < 4 and p.card < 52 and List.contains(list_at(dealt_hands, p.seat), p.card) and (trick_hand < hand_no or !List.contains(held, p.card)))
    and distinct(List.map(plays, |p| p.card)) == 4
    and winner < 4
    and winner == (trick_winner(plays)).seat
    and line == "trick ${U64.to_str(trick_no)}: ${shown}; ${seat_name(winner)} takes it"
}

## Journal lines a real match can produce. A reveal may only name a hand
## that has already ended, so a forged journal cannot publish the current
## hands through records. `global_trick_idx` is the position of this line
## among all trick lines of the match when it is a trick line.
journal_line_ok : Str, U64, Str, U64, List(U64), U64 -> Bool
journal_line_ok = |line, hand_no, phase, seed, held, global_trick_idx| {
    prefixes = ["hand ", "trick ", "n bids ", "e bids ", "s bids ", "w bids ", "cpu acted for ", "hint used by ", "new match", "reset match", "rematch started", "match over"]
    known = List.any(prefixes, |p| Str.starts_with(line, p))
    hand_shape = if Str.starts_with(line, "hand ") {
        Str.contains(line, " dealt by ") or Str.contains(line, " reveal ") or Str.contains(line, ": ")
    } else {
        Bool.True
    }
    ## A reveal must be the exact deal the seed produced for that finished
    ## hand, so a forged journal cannot publish the current hands dressed
    ## as an old reveal; any other line naming a card still held (or on
    ## the table) is likewise a leak, since real lines name only cards
    ## already played. Trick lines are the exception handled above: they
    ## are checked exactly against the hand they were played in, whose
    ## cards may be held again in a later hand.
    reveal_ok = if Str.contains(line, " reveal ") {
        parts = Str.split_on(line, " ")
        reveal_hand = RocText.digits_u64_or(List.get(parts, 1) ?? "", 12, 9999)
        if List.len(parts) < 4 or (List.get(parts, 0) ?? "") != "hand" or (List.get(parts, 2) ?? "") != "reveal" or reveal_hand < 1 or !(reveal_hand < hand_no or (reveal_hand == hand_no and phase == "over")) {
            Bool.False
        } else if (List.get(parts, 3) ?? "") == "deck" {
            line == "hand ${U64.to_str(reveal_hand)} reveal deck ${deck_text(shuffled(seed, reveal_hand))} commitment ok"
        } else {
            seat = seat_index(List.get(parts, 3) ?? "")
            deck = shuffled(seed, reveal_hand)
            first = first_seat(reveal_hand)
            dealt_hand = sort_cards(List.map(List.keep_if(RocList.indices(52), |k| (first + k) % 4 == seat), |k| List.get(deck, k) ?? 0))
            seat < 4 and line == "hand ${U64.to_str(reveal_hand)} reveal ${seat_name(seat)} dealt ${deck_text(dealt_hand)}"
        }
    } else {
        Bool.True
    }
    held_ok = Str.contains(line, " reveal ") or Str.starts_with(line, "trick ") or !List.any(held, |c| Str.contains(line, card_name(c)))
    trick_ok = if Str.starts_with(line, "trick ") { trick_line_ok(line, global_trick_idx, seed, hand_no, held) } else { Bool.True }
    known and hand_shape and reveal_ok and held_ok and trick_ok and List.len(Str.to_utf8(line)) <= 400
}

## The stored message, sanitised: gameplay messages that name no held card
## survive, a hint survives only if it is exactly the suggestion the CPU
## would give the seat on turn now, and anything else (errors, forged
## reveals, arbitrary text) becomes a neutral ready line, so a forged
## snapshot cannot publish a hand or a fake result through the message.
## The one message naming a card on the table - the play just made, which
## is public - survives only when it is exactly that play (or its `cpu`
## form); a forged PLAYED naming a card still in a hand is sanitised.
restored_msg : Model, Str -> Str
restored_msg = |model, msg| {
    held = List.fold(model.hands, List.map(model.trick, |p| p.card), |acc, h| List.concat(acc, h))
    played_exact = if List.is_empty(model.trick) {
        ""
    } else {
        last = play_at(model.trick, List.len(model.trick) - 1)
        "PLAYED ${seat_name(last.seat)} ${card_name(last.card)}"
    }
    hint_exact = if model.phase == "bid" {
        "HINT bid ${U64.to_str(cpu_bid(model, model.turn))} (nil pays 100 only if you take nothing; -5 ${team_name(model.turn % 2)})"
    } else if model.phase == "play" {
        "HINT play ${card_name(cpu_card(model, model.turn))} (-5 ${team_name(model.turn % 2)})"
    } else {
        ""
    }
    prefixes = ["DEAL ", "VIEWER ", "NEW ", "RESET ", "CPU ", "NEXT ", "BID ", "PLAYED ", "TRICK ", "HAND ", "OVER ", "READY ", "ERROR: ", "NOTICE: "]
    # The help text reveals nothing, so it survives a restore and a world
    # host's checkpoint probe sees the same records (#32066).
    if msg == help_text {
        msg
    } else if List.len(Str.to_utf8(msg)) > 400 or Str.contains(msg, " reveal ") {
        "READY spades - restored; type help for commands"
    } else if Str.starts_with(msg, "HINT ") {
        if msg == hint_exact or msg == "${hint_exact} (already shown; no extra charge)" {
            msg
        } else {
            "HINT used by ${seat_name(model.turn)} (suggestion hidden after restore)"
        }
    } else if played_exact != "" and (msg == played_exact or msg == "CPU ${played_exact}") {
        msg
    } else if List.any(prefixes, |p| Str.starts_with(msg, p)) and !List.any(held, |c| Str.contains(msg, card_name(c))) {
        msg
    } else {
        "READY spades - restored; type help for commands"
    }
}

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment and the original hands are always the dealer's own, and
## then checks the stored state against that deal: every remaining card
## belongs to the seat that was dealt it, hand sizes, trick order, turn,
## bid pattern, trick counts, broken-spades, winner/scores and journal
## shape must all be reachable. Anything else is rejected to a fresh match
## with an explanatory message instead of being silently trusted.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => snapshot_rejected(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "SPADES1" {
            snapshot_rejected(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            target = RocJson.get_u64_or(obj, "target", default_target)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            phase = RocJson.get_string_or(obj, "phase", "")
            viewer = RocJson.get_string_or(obj, "viewer", "")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or target < 10 or target > 2000 or !List.any(["bid", "play", "over"], |p| p == phase) {
                snapshot_rejected(0)
            } else {
                dealt = deal({ ..new_match(seed, target, "n"), hand_no: hand_no - 1 })
                hands = List.map(RocJson.get_array_or(obj, "hands", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                bids = List.map(RocJson.get_array_or(obj, "bids", []), |v| json_num_or(v, no_bid))
                trick = parse_plays(RocJson.get_string_or(obj, "trick", ""))
                last_trick = parse_plays(RocJson.get_string_or(obj, "last_trick", ""))
                won = List.map(RocJson.get_array_or(obj, "won", []), |v| json_num(v))
                scores = List.map(RocJson.get_array_or(obj, "scores", []), |v| parse_i64(RocJson.as_string_or(v, "")))
                bags = List.map(RocJson.get_array_or(obj, "bags", []), |v| json_num(v))
                tricks = RocJson.get_u64_or(obj, "tricks", 99)
                turn = RocJson.get_u64_or(obj, "turn", 99)
                last_winner = RocJson.get_u64_or(obj, "last_winner", 99)
                winner_raw = RocJson.get_u64_or(obj, "winner", 99)
                broken = RocJson.get_bool_or(obj, "broken", Bool.False)
                steps_raw = RocJson.get_u64_or(obj, "steps", 0)
                assists_raw = List.map(RocJson.get_array_or(obj, "assists", []), |v| json_num(v))
                assists = if List.is_empty(assists_raw) { [0, 0] } else { assists_raw }
                abandons = RocJson.get_u64_or(obj, "abandons", 0)
                journal = Panel.journal_read(obj, max_journal)
                home_raw = RocJson.get_string_or(obj, "home", "")
                home = if List.any(seat_names, |n| n == home_raw) { home_raw } else if List.any(seat_names, |n| n == viewer) { viewer } else { "n" }
                held = List.fold(hands, List.map(trick, |p| p.card), |acc, h| List.concat(acc, h))
                first = first_seat(hand_no)
                leader = if tricks == 0 { first } else { last_winner }
                shape_ok = List.len(hands) == 4 and List.len(bids) == 4 and List.len(won) == 4 and List.len(scores) == 2 and List.len(bags) == 2 and tricks <= 13 and turn < 4 and last_winner < 4 and winner_raw <= 2 and steps_raw <= 10000000 and abandons <= 1000000 and (List.is_empty(assists_raw) or List.len(assists_raw) == 2) and List.all(assists, |a| a <= 1000000) and (List.any(seat_names, |n| n == viewer) or viewer == "spectator") and (home_raw == "" or List.any(seat_names, |n| n == home_raw))
                cards_ok = List.all(held, |c| c < 52) and distinct(held) == List.len(held) and tricks <= 13 and List.len(held) == 52 - tricks * 4
                subset_ok = List.all(RocList.indices(4), |s| List.all(list_at(hands, s), |c| List.contains(list_at(dealt.dealt, s), c)) and List.all(List.keep_if(trick, |p| p.seat == s), |p| List.contains(list_at(dealt.dealt, s), p.card)) and (phase == "bid" or List.all(List.keep_if(last_trick, |p| p.seat == s), |p| List.contains(list_at(dealt.dealt, s), p.card))))
                sizes_ok = List.all(RocList.indices(4), |s| List.len(list_at(hands, s)) + tricks + List.len(List.keep_if(trick, |p| p.seat == s)) == 13)
                turn_dist = (turn + 4 - first) % 4
                bids_ok = List.all(bids, |b| b <= 13 or b == no_bid) and (if phase == "bid" { List.all(RocList.indices(4), |s| ((s + 4 - first) % 4 < turn_dist) == (at(bids, s) != no_bid)) } else { List.all(bids, |b| b != no_bid) })
                counts_ok = List.fold(won, 0, |acc, w| acc + w) == tricks and List.all(won, |w| w <= tricks) and List.all(bags, |b| b < 10)
                trick_ok = plays_consecutive(trick) and plays_consecutive(last_trick) and List.len(trick) <= 3 and (List.is_empty(trick) or (play_at(trick, 0)).seat == leader)
                turn_ok = if phase == "bid" { Bool.True } else if List.is_empty(trick) { turn == leader } else { turn == ((play_at(trick, List.len(trick) - 1)).seat + 1) % 4 }
                follow_ok = List.is_empty(trick) or List.all(trick, |p| p.seat == (play_at(trick, 0)).seat or suit(p.card) == suit((play_at(trick, 0)).card) or !List.any(list_at(hands, p.seat), |c| suit(c) == suit((play_at(trick, 0)).card)))
                broken_ok = (!List.any(trick, |p| suit(p.card) == spade_suit) or broken) and (broken or List.len(List.keep_if(held, |c| suit(c) == spade_suit)) == 13)
                winner_score = if winner_raw < 2 { List.get(scores, winner_raw) ?? 0 } else { 0 }
                loser_score = if winner_raw < 2 { List.get(scores, 1 - winner_raw) ?? 0 } else { 0 }
                phase_ok = if phase == "bid" {
                    tricks == 0 and List.is_empty(trick) and List.all(won, |w| w == 0) and !broken and winner_raw == 2 and (List.is_empty(last_trick) or List.len(last_trick) == 4)
                } else if phase == "play" {
                    tricks < 13 and winner_raw == 2 and (if tricks == 0 { List.is_empty(last_trick) } else { List.len(last_trick) == 4 and (trick_winner(last_trick)).seat == last_winner })
                } else {
                    tricks == 13 and List.is_empty(trick) and List.len(last_trick) == 4 and (trick_winner(last_trick)).seat == last_winner and broken and winner_raw < 2 and winner_score >= target.to_i64_wrap() and winner_score > loser_score
                }
                scores_ok = List.all(scores, |s| s <= hand_no.to_i64_wrap() * 500 and s >= 0 - hand_no.to_i64_wrap() * 500)
                ## Before any hand is scored the only score movement is hint
                ## charges, so a positive (or non-multiple-of-5) score or
                ## any bags in hand 1 is forged, not a near-win.
                hand1_ok = hand_no > 1 or (bags == [0, 0] and List.all(scores, |s| s <= 0 and (0 - s) % 5.I64 == 0))
                ## Trick lines present are a suffix of the match's trick
                ## lines (complete, or oldest dropped by the journal cap),
                ## so each one's global position - and with it the hand it
                ## was played in - follows from the count. More trick
                ## lines than the match has played is forged.
                trick_line_count = List.len(List.keep_if(journal, |line| Str.starts_with(line, "trick ")))
                expected_tricks = 13 * (hand_no - 1) + (if tricks <= 13 { tricks } else { 13 })
                trick_offset = if expected_tricks >= trick_line_count { expected_tricks - trick_line_count } else { 0 }
                journal_ok = trick_line_count <= expected_tricks and List.all(RocList.indices(List.len(journal)), |j| {
                    line = List.get(journal, j) ?? ""
                    ordinal = List.len(List.keep_if(List.take_first(journal, j), |l| Str.starts_with(l, "trick ")))
                    journal_line_ok(line, hand_no, phase, seed, held, trick_offset + ordinal)
                })
                if !shape_ok or !cards_ok or !subset_ok or !sizes_ok or !bids_ok or !counts_ok or !trick_ok or !turn_ok or !follow_ok or !broken_ok or !phase_ok or !scores_ok or !hand1_ok or !journal_ok {
                    snapshot_rejected(0)
                } else {
                    candidate = {
                        ..dealt,
                        hands: List.map(hands, sort_cards),
                        bids: bids,
                        phase: phase,
                        turn: turn,
                        trick: trick,
                        last_trick: if phase == "bid" { [] } else { last_trick },
                        last_winner: if phase == "bid" { 0 } else { last_winner },
                        tricks: tricks,
                        broken: broken,
                        won: won,
                        scores: scores,
                        bags: bags,
                        winner: winner_raw,
                        viewer: viewer,
                        home: home,
                        journal: journal,
                        steps: steps_raw,
                        last_msg: "READY spades",
                        assists: assists,
                        abandons: abandons,
                    }
                    { ..candidate, last_msg: restored_msg(candidate, Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY spades"))) }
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
        if seat < 4 and card < 52 { List.append(acc, { seat: seat, card: card }) } else { acc }
    })
}

parse_cards : Str -> List(U64)
parse_cards = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_card), |c| c < 52)
}

## `-40` or `120`; 0 when it is not a number.
parse_i64 : Str -> I64
parse_i64 = |text| {
    bytes = Str.to_utf8(text)
    if (List.first(bytes) ?? 0) == 45 {
        0 - RocText.digits_u64_or(RocText.text_of(List.drop_first(bytes, 1)), 12, 0).to_i64_wrap()
    } else {
        RocText.digits_u64_or(text, 12, 0).to_i64_wrap()
    }
}

json_num_or : RocJson, U64 -> U64
json_num_or = |v, fallback| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, fallback)
    Err(_) => fallback
}

team_name : U64 -> Str
team_name = |team| List.get(team_names, team) ?? "none"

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
seat_index = |name| List.fold(RocList.indices(4), 4, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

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

## Every seat bids the same number in turn.
bid_all : Model, Str -> Model
bid_all = |model, word| List.fold(RocList.indices(4), model, |m, _| run(m, ["as ${seat_name(m.turn)}", "bid ${word}"]))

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

ButtonRun : { model : Model, ok : Bool }

## Play using only commands declared in the current Buttons row: `cpu` while
## waiting, a bid button on the viewer's bidding turn, a legal-play button
## on the viewer's playing turn. Every step checks its command was declared.
button_run : Model, U64 -> ButtonRun
button_run = |model, count| {
    if model.phase == "over" {
        { model: model, ok: Bool.True }
    } else if count == 0 {
        { model: model, ok: Bool.False }
    } else {
        seat = acting_seat(model)
        command = if seat != model.turn {
            "cpu"
        } else if model.phase == "bid" {
            "bid 3"
        } else {
            "play ${card_name(List.first(legal_cards(model, seat)) ?? 52)}"
        }
        declared = Str.contains(Str.join_with(projection(model, model.viewer), "\n"), "[${command}]")
        next = update(model, 1, command)
        rest = button_run(next, count - 1)
        { model: rest.model, ok: declared and rest.ok and !Str.starts_with(next.last_msg, "ERROR:") }
    }
}

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
expect parse_card("10s") == parse_card("TS") and suit(parse_card("as")) == spade_suit and parse_card("1S") == 52 and parse_card("") == 52

# Bids: nil and 0 are nil, 1 to 13 are bids, the rest are refused.
expect parse_bid("nil") == 0 and parse_bid("0") == 0 and parse_bid("13") == 13 and parse_bid("14") == no_bid and parse_bid("x") == no_bid

# The deal: every card once, 13 each, the commitment matches, the same seed
# gives the same deal, and the seat left of the dealer bids first.
expect {
    m = init(7)
    all = List.fold(m.hands, [], |acc, h| List.concat(acc, h))
    List.all(m.hands, |h| List.len(h) == 13 and sort_cards(h) == h)
    and distinct(all) == 52
    and m.commit == commitment(1, m.deck)
    and snapshot(init(7)) == snapshot(m)
    and m.phase == "bid"
    and m.turn == 1
    and m.last_msg == "DEAL hand 1 dealer n BID e"
}

# Projections: a seat sees its own hand and nobody else's; a spectator sees
# none; records carry no card of any hand.
expect {
    m = init(7)
    n_hand = deck_text(hand_of(m, 0))
    as_n = Str.join_with(projection(m, "n"), "\n")
    as_e = Str.join_with(projection(m, "e"), "\n")
    as_spec = Str.join_with(projection(m, "spectator"), "\n")
    rec = records(m)
    Str.contains(as_n, "partner: s")
    and Str.contains(as_e, "your bid: 1 to 13 or nil")
    and !Str.contains(as_spec, "spades:")
    and Str.contains(as_spec, "cards held: n=13 e=13 s=13 w=13")
    and !Str.contains(rec, n_hand)
    and !Str.contains(stdio_view(run(m, ["as spectator"])), "spades:")
}

# Bidding goes in turn, refuses junk and spectators, and then play starts
# with the seat left of the dealer.
expect {
    m0 = init(7)
    m1 = run(m0, ["as n", "bid 3"])
    m2 = run(m0, ["as e", "bid 14"])
    m3 = run(m0, ["as spectator", "bid 3"])
    m4 = run(m0, ["as e", "bid 4", "as s", "bid nil", "as w", "bid 2", "as n", "bid 3"])
    Str.starts_with(m1.last_msg, "ERROR: not_your_turn - e bids now")
    and Str.starts_with(m2.last_msg, "ERROR: invalid_bid - no bid recorded")
    and Str.starts_with(m3.last_msg, "ERROR: spectator_cannot_act")
    and m4.phase == "play"
    and m4.bids == [3, 4, 0, 2]
    and m4.turn == 1
    and Str.contains(m4.last_msg, "PLAY e leads")
    and Str.contains(Str.join_with(projection(m4, "spectator"), "\n"), "bids: n=3 e=4 s=nil w=2")
    and Str.starts_with(run(m4, ["as n", "bid 5"]).last_msg, "ERROR: not_bidding")
}

# Spades cannot be led before one is played, unless the leader holds only
# spades; a seat that can follow suit must.
expect {
    base = bid_all(init(7), "3")
    hand = [parse_card("3S"), parse_card("5C")]
    m = { ..base, hands: RocList.replace_at(base.hands, 0, hand), trick: [], turn: 0, viewer: "n" }
    only_spades = { ..m, hands: RocList.replace_at(base.hands, 0, [parse_card("3S")]) }
    led_club = { ..m, trick: [{ seat: 3, card: parse_card("9C") }] }
    illegal(m, 0, parse_card("3S")) == "spades_not_broken"
    and illegal({ ..m, broken: Bool.True }, 0, parse_card("3S")) == ""
    and illegal(only_spades, 0, parse_card("3S")) == ""
    and illegal(led_club, 0, parse_card("3S")) == "must_follow_suit"
    and illegal(led_club, 0, parse_card("5C")) == ""
}

# Spades trump: the lowest spade beats the led suit's ace, and an off-suit
# card never wins.
expect {
    trick = [
        { seat: 0, card: parse_card("KH") },
        { seat: 1, card: parse_card("AH") },
        { seat: 2, card: parse_card("2S") },
        { seat: 3, card: parse_card("AD") },
    ]
    no_trump = [
        { seat: 0, card: parse_card("KH") },
        { seat: 1, card: parse_card("AD") },
        { seat: 2, card: parse_card("3H") },
        { seat: 3, card: parse_card("AC") },
    ]
    two_trumps = List.append(List.take_first(trick, 3), { seat: 3, card: parse_card("5S") })
    trick_winner(trick).seat == 2 and trick_winner(no_trump).seat == 0 and trick_winner(two_trumps).seat == 3
}

# Scoring: a made contract with overtricks, a set, a made and a failed nil,
# and ten bags costing 100.
expect {
    made = team_result([4, 2, 3, 1], [5, 2, 3, 3], 0, 0)
    set_t = team_result([4, 2, 3, 1], [5, 1, 6, 1], 1, 0)
    nil_made = team_result([0, 2, 5, 1], [0, 2, 6, 5], 0, 0)
    nil_failed = team_result([0, 2, 5, 1], [2, 2, 4, 5], 0, 0)
    bagged = team_result([4, 2, 3, 1], [5, 2, 3, 3], 0, 9)
    made.delta == 71 and made.bags == 1
    and set_t.delta == -30 and set_t.bags == 0
    and nil_made.delta == 151 and nil_made.bags == 1
    and nil_failed.delta == -150 and nil_failed.bags == 2
    and bagged.delta == -29 and bagged.bags == 0 and bagged.penalty
    and Str.contains(nil_failed.note, "n nil failed")
}

# A whole hand: 13 tricks, every trick counted once, the reveal checks the
# commitment, and hand 2 deals with e as dealer.
expect {
    m = autoplay(bid_all(init(7), "3"), 52)
    journal = Str.join_with(m.journal, "\n")
    m.hand_no == 2
    and m.phase == "bid"
    and m.turn == 2
    and Str.contains(journal, "hand 1 reveal deck ")
    and Str.contains(journal, "commitment ok")
    and Str.contains(journal, "hand 1 reveal n dealt ")
    and Str.contains(m.last_msg, "DEAL hand 2 dealer e BID s")
    and List.all(m.hands, |h| List.len(h) == 13)
    and List.len(m.scores) == 2
    and List.is_empty(m.last_trick)
}

# The match ends when a team reaches the target and is ahead; a tie at the
# target deals another hand.
expect {
    base = bid_all(init(7), "3")
    won = { ..base, scores: [480, 200], bids: [3, 3, 3, 3], won: [4, 3, 3, 3], tricks: 13 }
    tied = { ..base, scores: [470, 470], bids: [3, 3, 3, 3], won: [3, 3, 3, 3], tricks: 13 }
    m = end_hand(won)
    t = end_hand(tied)
    m.phase == "over" and m.winner == 0 and Str.contains(m.last_msg, "OVER ns won")
    and t.phase == "bid" and t.hand_no == 2
}

# Snapshot and restore keep the game mid-trick, negative scores included; a
# tampered snapshot with a duplicated card is refused with an explanation.
# An idle snapshot carries no assist/abandon keys (legacy byte-identical).
expect {
    m0 = autoplay(bid_all(init(11), "2"), 6)
    m = { ..m0, scores: [-40, -5], bags: [0, 0] }
    back = restore(snapshot(m))
    bad = snapshot({ ..m, hands: RocList.replace_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    snapshot(back) == snapshot(m)
    and back.scores == [-40, -5]
    and Str.starts_with(restore(bad).last_msg, "ERROR: snapshot_rejected")
    and restore(bad).hand_no == 1
    and Str.starts_with(restore("nope").last_msg, "ERROR: snapshot_rejected")
    and !Str.contains(snapshot(init(7)), "assists")
    and snapshot(restore(snapshot(init(7)))) == snapshot(init(7))
}

# Solo CPU + hint + next (lane SK): cpu bids all four seats and plays the
# hand out, hint only answers the seat on turn, next rematches.
expect {
    bid = List.fold(RocList.indices(4), init(7), |acc, _| update(acc, 1, "cpu"))
    m = List.fold(RocList.indices(60), init(7), |acc, _| update(acc, 1, "cpu"))
    turn_seat = seat_name(init(7).turn)
    hinted = run(init(7), ["as ${turn_seat}", "hint"])
    over = { ..init(7), phase: "over", winner: 0 }
    nxt = run(over, ["next"])
    bid.phase == "play"
    and (m.hand_no >= 2 or m.phase == "over")
    and Str.starts_with(hinted.last_msg, "HINT bid ")
    and nxt.seed == 8 and nxt.phase == "bid" and nxt.target == 600
    and Str.contains(Str.join_with(projection(init(7), "n"), "\n"), "Buttons: [cpu] [as spectator] [help] [reset]")
    and !Str.contains(Str.join_with(projection(init(7), "n"), "\n"), "[Cpu]")
}

# Buttons are exact lowercase commands valid now, commands/aliases are
# case-insensitive, and empty/unknown input explains itself without acting.
expect {
    m0 = init(7)
    waiting = Str.join_with(projection(m0, "n"), "\n")
    bidding = run(m0, ["as e"])
    bid_row = Str.join_with(projection(bidding, "e"), "\n")
    playing = bid_all(m0, "3")
    play_row = Str.join_with(projection(playing, "e"), "\n")
    Str.contains(waiting, "Buttons: [cpu] [as spectator] [help] [reset]")
    and Str.contains(waiting, "GOAL: first to 500") and Str.contains(waiting, "SCORE: ns=0") and Str.contains(waiting, "GRADE: pending")
    and Str.contains(bid_row, "[bid nil]") and Str.contains(bid_row, "[bid 13]") and Str.contains(bid_row, "[hint]")
    and List.all(legal_cards(playing, 1), |c| Str.contains(play_row, "[play ${card_name(c)}]"))
    and List.all(["cpu", "as spectator", "help", "reset"], |cmd| !Str.starts_with(run(m0, [cmd]).last_msg, "ERROR:"))
    and List.all(["bid nil", "bid 13", "hint", "cpu", "help", "reset"], |cmd| !Str.starts_with(run(bidding, [cmd]).last_msg, "ERROR:"))
    and Str.starts_with(run(m0, ["CPU"]).last_msg, "CPU BID e")
    and Str.starts_with(run(m0, ["HeLp"]).last_msg, "COMMANDS:")
    and Str.starts_with(run(m0, ["AUTO"]).last_msg, "CPU BID e")
    and at(run(m0, ["As E", "BID NIL"]).bids, 1) == 0
    and Str.starts_with(run(m0, ["as e", "SUGGEST"]).last_msg, "HINT bid ")
    and Str.starts_with(run(m0, [""]).last_msg, "NOTICE: empty command")
    and Str.starts_with(run(m0, ["frobnicate"]).last_msg, "ERROR: unknown_command")
    and run(m0, ["frobnicate"]).bids == m0.bids
    and Str.starts_with(run(m0, ["as x"]).last_msg, "ERROR: invalid_viewer")
    and Str.starts_with(run(m0, ["next"]).last_msg, "ERROR: match_in_progress")
}

# A hint costs 5 and an assist, repeats free, and its suggestion never
# reaches records, the journal, or another viewer's message.
expect {
    hinted = run(init(7), ["as e", "hint"])
    hinted.scores == [0, -5] and hinted.assists == [1, 1]
}
expect {
    hinted = run(init(7), ["as e", "hint"])
    repeat = run(hinted, ["hint"])
    repeat.scores == [0, -5] and repeat.assists == [1, 1] and Str.contains(repeat.last_msg, "no extra charge")
    and run(repeat, ["hint"]).last_msg == repeat.last_msg
}
expect {
    hinted = run(init(7), ["as e", "hint"])
    switched = run(hinted, ["as n"])
    Str.contains(records(hinted), "suggestion hidden in records")
    and !Str.contains(records(hinted), hinted.last_msg)
    and Str.contains(display_msg({ ..hinted, viewer: "n" }), "suggestion hidden from n")
    and !Str.contains(stdio_view(switched), hinted.last_msg)
    and Str.contains(Str.join_with(hinted.journal, "\n"), "hint used by e")
}
expect {
    hinted = run(init(7), ["as e", "hint"])
    snapshot(restore(snapshot(hinted))) == snapshot(hinted)
    and Str.starts_with(run(init(7), ["hint"]).last_msg, "ERROR: hint_only_on_your_turn")
}

# Reset preserves the setup, new/next carry steps/assists/abandons, and
# abandoning or replaying a known deal counts against the grade.
expect {
    started = run(init(7), ["cpu"])
    reset = run(started, ["reset"])
    idle_reset = run(init(7), ["reset"])
    fresh = run(started, ["new 9 100"])
    over = { ..init(7), phase: "over", winner: 0, scores: [520, 100] }
    over_reset = run(over, ["reset"])
    reset.seed == 7 and reset.target == 500 and reset.viewer == "n"
    and reset.abandons == 1 and reset.assists == [0, 0] and reset.steps == 2
    and List.all(reset.bids, |b| b == no_bid)
    and snapshot(restore(snapshot(reset))) == snapshot(reset)
    and idle_reset.abandons == 0
    and fresh.seed == 9 and fresh.target == 100 and fresh.abandons == 1
    and fresh.assists == [0, 0] and fresh.steps == 2
    and Str.starts_with(run(started, ["new 0 5"]).last_msg, "ERROR: invalid_seed")
    and run(started, ["new 0 5"]).seed == 7
    and over_reset.abandons == 1 and over_reset.target == 500 and over_reset.seed == 7
}

# Danger lines are live, grades are capped by target tier and lowered by
# assists/abandons, and crossing two bag thresholds costs 200.
expect {
    base = bid_all(init(7), "3")
    danger = { ..base, bags: [8, 9], bids: [0, 3, 3, 3], won: [1, 2, 2, 2], tricks: 7, scores: [450, 100] }
    proj = Str.join_with(projection(danger, "spectator"), "\n")
    set_locked = { ..base, bids: [6, 3, 6, 3], won: [2, 3, 2, 3], tricks: 10 }
    low = { ..init(7), phase: "over", winner: 0, target: 10, scores: [60, 0] }
    clean = { ..init(7), phase: "over", winner: 0, scores: [600, 100] }
    assisted = { ..clean, assists: [50, 0], abandons: 2 }
    double_bagged = team_result([1, 9, 0, 9], [12, 0, 1, 0], 0, 9)
    Str.contains(proj, "DANGER ns bags 9/10")
    and Str.contains(proj, "DANGER ew bags 9/10")
    and Str.contains(proj, "DANGER n nil failed")
    and Str.contains(proj, "DANGER ns match point")
    and Str.contains(Str.join_with(projection(set_locked, "spectator"), "\n"), "DANGER ns set locked")
    and grade_score(low) == 59 and grade_letter(grade_score(low)) == "D"
    and grade_score(clean) == 100 and grade_letter(grade_score(clean)) == "S"
    and grade_score(assisted) == 40 and grade_letter(grade_score(assisted)) == "F"
    and double_bagged.delta == -279 and double_bagged.bags == 1 and double_bagged.penalty
}

# Forged snapshots are rejected: swapped hands, an invented winner, a wrong
# turn, impossible scores, and a journal revealing the current hand.
expect {
    m0 = init(7)
    swapped = snapshot({ ..m0, hands: [hand_of(m0, 1), hand_of(m0, 0), hand_of(m0, 2), hand_of(m0, 3)] })
    forged_winner = snapshot({ ..m0, phase: "over", winner: 0, scores: [520, 100] })
    mid = autoplay(bid_all(init(11), "2"), 6)
    forged_turn = snapshot({ ..mid, turn: (mid.turn + 1) % 4 })
    forged_scores = snapshot({ ..m0, scores: [9999, 0] })
    forged_journal = snapshot({ ..m0, journal: ["hand 1 reveal n dealt AS KS"] })
    Str.starts_with(restore(swapped).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(forged_winner).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(forged_turn).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(forged_scores).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(forged_journal).last_msg, "ERROR: snapshot_rejected")
    and snapshot(restore(snapshot(mid))) == snapshot(mid)
}

# WIN and LOSE played to completion through the final trick: ns takes the
# match in one, ew takes it from the viewer in the other, both graded, and
# next escalates only for the winning viewer. The win grades A, not S:
# bid_all peeks at e/s/w (3 ns assists) and the run peeks again at e/s/w
# to play their cards (3 more), and ns ends with 4 bags, so the grade is
# 100 - 6 assists - 4 bags = 90.
expect {
    base = bid_all(init(7), "3")
    win_start = { ..base, viewer: "n", phase: "play", turn: 0, trick: [], last_trick: [], last_winner: 0, tricks: 12, broken: Bool.True, bids: [3, 3, 3, 3], won: [6, 3, 3, 0], scores: [480, 200], bags: [0, 0], hands: [[parse_card("AS")], [parse_card("2C")], [parse_card("3C")], [parse_card("4C")]] }
    win = run(win_start, ["as n", "play AS", "as e", "play 2C", "as s", "play 3C", "as w", "play 4C"])
    lose_start = { ..base, viewer: "n", phase: "play", turn: 1, trick: [], last_trick: [], last_winner: 1, tricks: 12, broken: Bool.True, bids: [3, 3, 3, 3], won: [3, 6, 0, 3], scores: [200, 480], bags: [0, 0], hands: [[parse_card("4C")], [parse_card("AS")], [parse_card("2C")], [parse_card("3C")]] }
    lose = run(lose_start, ["as e", "play AS", "as s", "play 2C", "as w", "play 3C", "as n", "play 4C"])
    win.phase == "over" and win.winner == 0 and win.scores == [544, 140]
    and Str.contains(win.last_msg, "OVER ns won") and Str.contains(win.last_msg, "GRADE: A (90/100")
    and Str.contains(Str.join_with(projection(win, "n"), "\n"), "Buttons: [next] [reset] [help]")
    and run(win, ["as n", "next"]).target == 600
    and lose.phase == "over" and lose.winner == 1 and lose.scores == [140, 544]
    and Str.contains(lose.last_msg, "OVER ew won") and Str.contains(lose.last_msg, "GRADE:")
    and run(lose, ["next"]).target == 400
    and Str.contains(run(lose, ["next"]).last_msg, "eased")
    and button_run(win_start, 10).ok and button_run(win_start, 10).model.phase == "over" and button_run(win_start, 10).model.winner == 0
    and button_run(lose_start, 10).ok and button_run(lose_start, 10).model.phase == "over" and button_run(lose_start, 10).model.winner == 1
    and Str.contains(records(win), "grade")
}

# Button-only path: from a short match, only commands declared in the
# Buttons row are sent, and the match still plays to a graded finish.
expect {
    started = run(init(7), ["new 7 10"])
    finished = button_run(started, 600)
    finished.ok
    and finished.model.phase == "over"
    and finished.model.winner < 2
    and Str.contains(finished.model.last_msg, "GRADE:")
    and Str.contains(Str.join_with(projection(finished.model, finished.model.viewer), "\n"), "Buttons: [next] [reset] [help]")
}

# Junk with extra arguments, and every other refusal, is loud and changes
# no game state at all - not even the step count.
expect {
    m0 = init(7)
    junk = ["bid 3 4", "cpu now", "as e extra", "new 7 500 9", "hint please", "reset hard", "play AS QS", "frobnicate", "as x", "new 0", "next"]
    List.all(junk, |cmd| {
        m = run(m0, [cmd])
        Str.starts_with(m.last_msg, "ERROR:") and m.steps == m0.steps and m.bids == m0.bids and m.hands == m0.hands and m.scores == m0.scores and m.viewer == m0.viewer and m.seed == m0.seed
    })
    and Str.starts_with(run(m0, ["cpu now"]).last_msg, "ERROR: extra_arguments")
}

# Peeking at another seat charges the home team even via spectator, the
# waiting Buttons row offers no peek, opposing cpu is free and home-team
# cpu (partner) counts.
expect {
    m0 = init(7)
    peeked = run(m0, ["as spectator", "as e"])
    home_again = run(peeked, ["as spectator", "as n"])
    opp_cpu = run(m0, ["cpu"])
    partner_cpu = run(m0, ["cpu", "cpu", "cpu", "cpu"])
    peeked.assists == [1, 0] and Str.contains(peeked.last_msg, "peek: assist charged to ns")
    and home_again.assists == [1, 0] and home_again.viewer == "n"
    and opp_cpu.assists == [0, 0]
    and partner_cpu.assists == [2, 0] and partner_cpu.phase == "play"
    and !Str.contains(Str.join_with(projection(m0, "n"), "\n"), "[as e]")
    and Str.contains(Str.join_with(projection(run(m0, ["as spectator"]), "spectator"), "\n"), "[as e]")
    and snapshot(restore(snapshot(peeked))) == snapshot(peeked)
}

# Cpu ducking never trumps in over a partner or fails its own nil with a
# low spade when a side-suit shed exists.
expect {
    base = bid_all(init(7), "3")
    nil_duck = { ..base, bids: [3, 0, 3, 3], trick: [{ seat: 0, card: parse_card("KH") }], turn: 1, hands: RocList.replace_at(base.hands, 1, [parse_card("2S"), parse_card("5C")]) }
    partner_winning = { ..base, bids: [3, 3, 3, 3], trick: [{ seat: 0, card: parse_card("KH") }, { seat: 1, card: parse_card("2H") }], turn: 2, hands: RocList.replace_at(base.hands, 2, [parse_card("2S"), parse_card("5C")]) }
    cpu_card(nil_duck, 1) == parse_card("5C")
    and cpu_card(partner_winning, 2) == parse_card("5C")
}

# Forged snapshots cannot publish current hands as an old reveal or via
# the message, and hand 1 cannot start near the target.
expect {
    hand2 = autoplay(bid_all(init(7), "3"), 52)
    forged_reveal = snapshot({ ..hand2, journal: List.append(hand2.journal, "hand 1 reveal n dealt ${deck_text(hand_of(hand2, 0))}") })
    m0 = init(7)
    forged_msg = snapshot({ ..m0, last_msg: "DEAL ${deck_text(hand_of(m0, 1))}" })
    forged_hint = snapshot({ ..m0, viewer: "e", last_msg: "HINT play ${card_name(List.first(hand_of(m0, 0)) ?? 0)} (-5 ew)" })
    near_win = snapshot({ ..m0, scores: [499, 0] })
    bagged = snapshot({ ..m0, bags: [9, 0] })
    Str.starts_with(restore(forged_reveal).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(forged_msg).last_msg, "READY spades")
    and !Str.contains(restore(forged_msg).last_msg, deck_text(hand_of(m0, 1)))
    and Str.contains(restore(forged_hint).last_msg, "suggestion hidden after restore")
    and Str.starts_with(restore(near_win).last_msg, "ERROR: snapshot_rejected")
    and Str.starts_with(restore(bagged).last_msg, "ERROR: snapshot_rejected")
    and snapshot(restore(snapshot(hand2))) == snapshot(hand2)
}

# Replaying a finished deal by naming its seed again counts as an abandon,
# next eases only for a home loss (floor 100), and a spectator home still
# escalates/eases by the home team.
expect {
    over = { ..init(7), phase: "over", winner: 0, scores: [520, 100] }
    replay = run(over, ["new 7 500"])
    fresh_seed = run(over, ["new 8 500"])
    low_loss = { ..init(7), phase: "over", winner: 1, target: 100, scores: [0, 120] }
    replay.abandons == 1 and fresh_seed.abandons == 0
    and run(low_loss, ["next"]).target == 100
    and run({ ..over, viewer: "spectator" }, ["next"]).target == 600
    and run({ ..low_loss, target: 500, viewer: "spectator" }, ["next"]).target == 400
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

# Swapping hidden opponents leaves the selected seat and spectator's
# projection unchanged; the affected authorized seat sees its new hand.
expect {
    m = init(7)
    swapped = { ..m, hands: [hand_of(m, 0), hand_of(m, 2), hand_of(m, 1), hand_of(m, 3)] }
    malformed = { ..m, hands: List.take_first(m.hands, 3) }
    projection(m, "n") == projection(swapped, "n")
        and projection(m, "spectator") == projection(swapped, "spectator")
        and projection(m, "e") != projection(swapped, "e")
        and !Str.contains(Str.join_with(projection(m, "invalid"), "\n"), "clubs:")
        and !Str.contains(Str.join_with(projection(malformed, "n"), "\n"), "clubs:")
}
