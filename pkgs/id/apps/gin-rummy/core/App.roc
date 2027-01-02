import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import cards.Cards
import kit.Panel
import primitives.Cohort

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
## - Arcade loop: `solo [seed] [target]` seats the human as p1 against a CPU
##   p2 that replies inside the same update; `duo` returns to hotseat (and
##   ends the CPU match, so the CPU hand can never be peeked and resumed).
##   Every projection ends with a state-aware `Buttons:` row whose labels
##   are exact typed commands (`take`, `discard KH`, `knock KH`, ...), so a
##   button deck, the text box and a terminal all drive the same update.
##   Only legal moves are offered. GOAL and DANGER lines state the race and
##   the live threats; a GRADE line grades the finished match. There is no
##   free oracle: the projection shows only your own melds, a throw must
##   name its card, and `hint` (which names the best throw) is one per hand.
##   A bare `new` restarts at the same target and viewer with a mixed seed.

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
    cpu : U64,
    hints : U64,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    difficulty : Str,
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
    cpu: if viewer == "solo" { 1 } else { 0 },
    hints: 0,
    journal: [],
    steps: 0,
    last_msg: "READY gin-rummy",
    difficulty: "normal",
})

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -------------------------------------------------------------------

shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 29)).deck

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
    hands = RocList.replace_at(RocList.replace_at([[], []], first, mine), model.dealer, theirs)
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
        hints: 0,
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
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    word = canonical(cmd.command)
    # 53 marks a missing card argument: a throw must name its card (the
    # Buttons row spells it out), so nothing throws itself optimally.
    card = if arg(cmd.args, 0) == "" { 53 } else { parse_card(arg(cmd.args, 0)) }
    result = if word == "" {
        { ..model, last_msg: "ERROR: empty_command" }
    } else if bad_args(word, cmd.args) != "" {
        { ..model, last_msg: "ERROR: ${bad_args(word, cmd.args)}" }
    } else match word {
        "as" => handle_as(model, arg(cmd.args, 0))
        "take" => act(model, "take", no_card)
        "pass" => act(model, "pass", no_card)
        "draw" => act(model, "draw", no_card)
        "discard" => act(model, "discard", card)
        "knock" => act(model, "knock", card)
        "gin" => act(model, "gin", card)
        "hint" => handle_hint(model)
        "solo" => handle_solo(model, cmd.args)
        "duo" => { ..model, viewer: "p1", cpu: 0, last_msg: "VIEWER p1 hotseat (solo starts a new CPU match)" }
        "wait" => { ..model, last_msg: if model.phase == "over" { "WAIT match over" } else { "WAIT ${seat_name(model.turn)} to ${phase_word(model.phase)}" } }
        "new" => handle_new(model, cmd.args)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE gin-rummy" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    stepped = if word == "" { result } else { { ..result, steps: result.steps + 1 } }
    if stepped.viewer == "solo" and word != "" and word != "help" and word != "hint" and word != "quit" {
        cpu_reply(stepped)
    } else {
        stepped
    }
}

## Argument-shape errors, so extra or missing arguments are never silently
## ignored. Unknown words fall through to the unknown-command error.
bad_args : Str, List(Str) -> Str
bad_args = |word, args| {
    n = List.len(args)
    if word == "as" and n != 1 {
        "usage as p1|p2|solo|spectator"
    } else if (word == "discard" or word == "knock" or word == "gin") and n > 1 {
        "unexpected_argument ${arg(args, 1)}"
    } else if (word == "new" or word == "solo") and n > 2 {
        "unexpected_argument ${arg(args, 2)}"
    } else if List.any(["take", "pass", "draw", "hint", "duo", "wait", "help", "quit"], |w| w == word) and n > 0 {
        "unexpected_argument ${arg(args, 0)}"
    } else {
        ""
    }
}

## Text aliases and the view's declared buttons, mapped to the one canonical
## command each means. An alias and its button produce the identical model,
## so replay and snapshots never depend on the spelling.
canonical : Str -> Str
canonical = |word|
    if word == "take" or word == "Take" or word == "TAKE" or word == "[take]" or word == "[Take]" or word == "[TAKE]" or word == "grab" or word == "pickup" {
        "take"
    } else if word == "pass" or word == "Pass" or word == "PASS" or word == "[pass]" or word == "[Pass]" or word == "[PASS]" or word == "skip" {
        "pass"
    } else if word == "draw" or word == "Draw" or word == "DRAW" or word == "[draw]" or word == "[Draw]" or word == "[DRAW]" or word == "stock" {
        "draw"
    } else if word == "discard" or word == "Discard" or word == "DISCARD" or word == "[discard]" or word == "[Discard]" or word == "[DISCARD]" or word == "throw" or word == "toss" or word == "drop" {
        "discard"
    } else if word == "knock" or word == "Knock" or word == "KNOCK" or word == "[knock]" or word == "[Knock]" or word == "[KNOCK]" {
        "knock"
    } else if word == "gin" or word == "Gin" or word == "GIN" or word == "[gin]" or word == "[Gin]" or word == "[GIN]" {
        "gin"
    } else if word == "hint" or word == "Hint" or word == "HINT" or word == "[hint]" or word == "[Hint]" or word == "[HINT]" {
        "hint"
    } else if word == "solo" or word == "Solo" or word == "SOLO" or word == "[solo]" or word == "[Solo]" or word == "[SOLO]" or word == "cpu" or word == "single" {
        "solo"
    } else if word == "duo" or word == "Duo" or word == "DUO" or word == "[duo]" or word == "[Duo]" or word == "versus" or word == "2p" {
        "duo"
    } else if word == "new" or word == "New" or word == "NEW" or word == "[new]" or word == "[New]" or word == "[NEW]" or word == "restart" or word == "reset" or word == "again" or word == "next" {
        "new"
    } else if word == "help" or word == "Help" or word == "HELP" or word == "[help]" or word == "[Help]" or word == "[HELP]" {
        "help"
    } else if word == "wait" or word == "Wait" or word == "WAIT" or word == "[wait]" {
        "wait"
    } else if word == "as" or word == "As" or word == "AS" {
        "as"
    } else if word == "quit" or word == "Quit" or word == "QUIT" or word == "[quit]" or word == "[Quit]" or word == "[QUIT]" {
        "quit"
    } else {
        word
    }

help_text : Str
help_text = "COMMANDS: solo [seed] [target] vs CPU | duo hotseat | as p1|p2|solo|spectator | take | pass | draw | discard <card> | knock <card> | gin <card> | hint (one per hand) | wait | new [seed] [target 10-1000] (bare new restarts, same target) | quit. The Buttons row lists exact commands for this state; type one verbatim or press it. Cards are rank then suit: AC, 7D, 10H or TH, KS. GOAL: first to the target; knock at 10 or less deadwood, gin at 0 for +25, undercut +25."

handle_as : Model, Str -> Model
handle_as = |model, raw_who| {
    who = if raw_who == "P1" { "p1" } else if raw_who == "P2" { "p2" } else if raw_who == "SOLO" { "solo" } else if raw_who == "SPECTATOR" { "spectator" } else { raw_who }
    if who == "p2" and model.cpu == 1 {
        { ..model, last_msg: "ERROR: cpu_hand_hidden" }
    } else if who == "solo" and model.cpu == 0 {
        { ..model, last_msg: "ERROR: solo_starts_a_new_match use solo" }
    } else if who == "solo" {
        { ..model, viewer: "solo", last_msg: "VIEWER solo (you are p1, CPU is p2)" }
    } else if seat_index(who) < 2 or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

## A bare `new` restarts at the same target and viewer with a mixed seed,
## so the match-over `new` button always deals a fresh quarter.
handle_new : Model, List(Str) -> Model
handle_new = |model, args| start_match(model, args, model.viewer)

handle_solo : Model, List(Str) -> Model
handle_solo = |model, args| {
    started = start_match(model, args, "solo")
    if Str.starts_with(started.last_msg, "ERROR:") {
        started
    } else {
        { ..started, last_msg: "SOLO you are p1 vs CPU p2. ${started.last_msg}" }
    }
}

start_match : Model, List(Str), Str -> Model
start_match = |model, args, viewer| {
    seed = if List.is_empty(args) { norm_seed(model.seed * 1103515245 + 12345) } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    # An omitted target keeps the current setup instead of wiping it.
    target = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { model.target }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if target < 10 or target > 1000 {
        { ..model, last_msg: "ERROR: invalid_target 10 to 1000" }
    } else {
        dealt = new_match(norm_seed(seed), target, viewer)
        # Restarting keeps the CPU seat even from a spectator/p1 viewer.
        fresh = { ..dealt, cpu: if viewer == "solo" { 1 } else if viewer == model.viewer { model.cpu } else { 0 } }
        { ..fresh, last_msg: "NEW match to ${U64.to_str(target)} ${fresh.last_msg}" }
    }
}

act : Model, Str, U64 -> Model
act = |model, action, card| {
    seat = if model.viewer == "solo" { 0 } else { seat_index(model.viewer) }
    if seat >= 2 {
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase == "over" {
        { ..model, last_msg: "ERROR: match_over" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else {
        chosen = card
        problem = refusal(model, seat, action, chosen)
        if problem != "" {
            { ..model, last_msg: "ERROR: ${problem}" }
        } else {
            apply(model, seat, action, chosen)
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
    } else if card == 53 {
        example = List.first(List.keep_if(hand, |c| c != model.taken)) ?? no_card
        "name_a_card ${action} ${card_name(example)}"
    } else if card == no_card {
        "unknown_card"
    } else if !List.contains(hand, card) {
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
            hands: RocList.replace_at(model.hands, seat, sort_cards(List.append(hand, top))),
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
            hands: RocList.replace_at(model.hands, seat, sort_cards(List.append(hand, card_drawn))),
            phase: "discard",
            passes: 3,
            taken: no_card,
        }
        logged = log(drew, "${who} draws from the stock")
        { ..logged, last_msg: "DRAW ${who}, ${U64.to_str(stock_left(drew))} left in the stock" }
    } else {
        thrown = {
            ..model,
            hands: RocList.replace_at(model.hands, seat, without(hand, card)),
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

# --- Guidance and the CPU --------------------------------------------------------

## The throw that leaves the least deadwood (never the card just taken),
## shedding the highest card on a tie. Drives the one-per-hand hint and
## the knock/gin button on offer; it is not shown for free.
best_throw : List(U64), U64 -> { card : U64, dead : U64 }
best_throw = |hand, taken|
    List.fold(List.keep_if(hand, |c| c != taken), { card: no_card, dead: 999 }, |acc, c| {
        d = best(without(hand, c)).dead
        if d < acc.dead or (d == acc.dead and value(c) > value(acc.card)) { { card: c, dead: d } } else { acc }
    })

throw_verb : U64 -> Str
throw_verb = |dead| if dead == 0 { "gin" } else if dead <= 10 { "knock" } else { "discard" }

## Deadwood left after taking the top discard and making the best throw.
take_preview : Model, U64 -> U64
take_preview = |model, seat| {
    hand = list_at(model.hands, seat)
    top = top_discard(model)
    best_throw(sort_cards(List.append(hand, top)), top).dead
}

## A hint that names a move is one per hand, refilled by the deal; asking
## while waiting, spectating or after the match costs nothing.
handle_hint : Model -> Model
handle_hint = |model| {
    seat = if model.viewer == "solo" { 0 } else { seat_index(model.viewer) }
    actionable = model.phase != "over" and seat < 2 and seat == model.turn
    if actionable and model.hints >= 1 {
        { ..model, last_msg: "ERROR: hint_spent_this_hand" }
    } else if actionable {
        { ..model, hints: model.hints + 1, last_msg: "${hint_text(model)} (hint spent; one per hand)" }
    } else {
        { ..model, last_msg: hint_text(model) }
    }
}

hint_text : Model -> Str
hint_text = |model| {
    seat = if model.viewer == "solo" { 0 } else { seat_index(model.viewer) }
    if model.phase == "over" {
        "HINT match over: ${seat_name(model.winner)} wins. new for a rematch, solo vs the CPU, duo for hotseat."
    } else if seat >= 2 {
        if model.cpu == 1 { "HINT spectating a CPU match: as solo to resume as p1." } else { "HINT spectating: as p1 or as p2 to play that seat, solo to start vs the CPU." }
    } else if seat != model.turn {
        if model.cpu == 1 and model.viewer == "solo" { "HINT CPU to ${phase_word(model.phase)}; wait lets it move; ${race_text(model)}." } else if model.cpu == 1 { "HINT CPU to ${phase_word(model.phase)}; as solo to let it move; ${race_text(model)}." } else { "HINT waiting for ${seat_name(model.turn)} to ${phase_word(model.phase)}; ${race_text(model)}." }
    } else if model.phase == "discard" {
        hand = list_at(model.hands, seat)
        pick = best_throw(hand, model.taken)
        left = best(without(hand, pick.card))
        "HINT ${throw_verb(pick.dead)} ${card_name(pick.card)} leaves deadwood ${U64.to_str(pick.dead)}: ${melds_text(left.melds)}${loose_text(left.loose)}."
    } else {
        hand = list_at(model.hands, seat)
        now = best(hand).dead
        top = top_discard(model)
        if model.phase == "draw" and (model.passes == 2 or List.is_empty(model.discard)) {
            "HINT draw from the stock; your deadwood is ${U64.to_str(now)}, knock needs 10 or less after a throw."
        } else if take_preview(model, seat) < now {
            "HINT take ${card_name(top)}: best throw then leaves deadwood ${U64.to_str(take_preview(model, seat))}, down from ${U64.to_str(now)}."
        } else if model.phase == "upcard" {
            "HINT pass ${card_name(top)}: taking it leaves deadwood ${U64.to_str(take_preview(model, seat))}, no better than your ${U64.to_str(now)}."
        } else {
            "HINT draw from the stock: taking ${card_name(top)} leaves deadwood ${U64.to_str(take_preview(model, seat))}, no better than your ${U64.to_str(now)}."
        }
    }
}

## Whether `card` connects with a hand: same rank, or a suited neighbour.
connects : U64, List(U64) -> Bool
connects = |card, hand| List.any(hand, |c| c != card and (rank(c) == rank(card) or (suit(c) == suit(card) and (rank(c) + 1 == rank(card) or rank(card) + 1 == rank(c)))))

## The CPU takes the top discard when it cuts its deadwood, or holds it
## level while connecting with the hand (pair/run potential the greedy
## deadwood count cannot see).
cpu_wants_top : Model -> Bool
cpu_wants_top = |model| {
    hand = list_at(model.hands, 1)
    !List.is_empty(model.discard) and (take_preview(model, 1) < best(hand).dead or (take_preview(model, 1) == best(hand).dead and connects(top_discard(model), hand)))
}

## The CPU knocks earlier as the stock runs down toward the wash, when a
## small knock wins the match, when the human is in gin range of the
## target, or when it leads big and wants the hand banked.
cpu_knock_at : Model -> U64
cpu_knock_at = |model| {
    base = if stock_left(model) <= 8 { 10 } else if stock_left(model) <= 16 { 7 } else { 5 }
    if needs(model, 1) <= 5 {
        10
    } else if (needs(model, 0) <= 10 or at(model.scores, 1) >= at(model.scores, 0) + 30) and base < 7 {
        7
    } else {
        base
    }
}

## How many cards in `cards` connect with another of them: the pair/run
## potential a throw should preserve.
potential : List(U64) -> U64
potential = |cards| List.fold(cards, 0, |acc, c| if connects(c, cards) { acc + 1 } else { acc })

## How safe a throw is: copies and suited neighbours already in the public
## discard pile are cards the human cannot be waiting on.
safety : U64, List(U64) -> U64
safety = |card, discard| List.fold(discard, 0, |acc, c| if rank(c) == rank(card) or (suit(c) == suit(card) and (rank(c) + 1 == rank(card) or rank(card) + 1 == rank(c))) { acc + 1 } else { acc })

## The CPU throw: least deadwood first, then preserving potential, then
## shedding a safe high card instead of feeding the human a connector.
cpu_throw : Model -> { card : U64, dead : U64 }
cpu_throw = |model| {
    hand = list_at(model.hands, 1)
    pick = List.fold(List.keep_if(hand, |c| c != model.taken), { card: no_card, dead: 999, key: 99999 }, |acc, c| {
        left = without(hand, c)
        d = best(left).dead
        key = d * 100 + 100 - potential(left) * 3 - safety(c, model.discard) * 2 - value(c)
        if key < acc.key { { card: c, dead: d, key: key } } else { acc }
    })
    { card: pick.card, dead: pick.dead }
}

cpu_step : Model -> Model
cpu_step = |model| {
    me = { ..model, viewer: "p2" }
    acted = if model.phase == "upcard" {
        if cpu_wants_top(model) { act(me, "take", no_card) } else { act(me, "pass", no_card) }
    } else if model.phase == "draw" {
        if model.passes != 2 and cpu_wants_top(model) { act(me, "take", no_card) } else { act(me, "draw", no_card) }
    } else {
        pick = cpu_throw(model)
        # At deadwood 1-2 with a deep stock the CPU hunts gin (+25) instead
        # of knocking into a possible undercut, unless the race is urgent.
        hunting = pick.dead > 0 and pick.dead <= 2 and stock_left(model) > 16 and needs(model, 1) > 25 and needs(model, 0) > 25
        word = if pick.dead == 0 { "gin" } else if pick.dead <= cpu_knock_at(model) and !hunting { "knock" } else { "discard" }
        act(me, word, pick.card)
    }
    { ..acted, viewer: "solo" }
}

## Play the CPU's whole turn (and its first move of a redealt hand) inside
## the human's update, so at rest it is the human to act or the match is
## over. The fuel cap is a safety net; any later command resumes the CPU.
cpu_loop : Model, U64 -> Model
cpu_loop = |model, fuel|
    if fuel == 0 or model.phase == "over" or model.turn != 1 {
        model
    } else {
        cpu_loop(cpu_step(model), fuel - 1)
    }

cpu_reply : Model -> Model
cpu_reply = |model| {
    if model.phase == "over" or model.turn != 1 {
        model
    } else {
        moved = cpu_loop(model, 12)
        { ..moved, last_msg: "${model.last_msg} | CPU: ${moved.last_msg}" }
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
    scores = RocList.replace_at(model.scores, winner, at(model.scores, winner) + points)
    boxes = RocList.replace_at(model.boxes, winner, at(model.boxes, winner) + 1)
    scored = log({ ..model, scores: scores, boxes: boxes }, "${note}; scores p1 ${U64.to_str(at(scores, 0))}, p2 ${U64.to_str(at(scores, 1))}")
    if at(scores, winner) >= model.target {
        totals = List.map(RocList.indices(2), |s| at(scores, s) + 25 * at(boxes, s) + (if s == winner { 100 } else { 0 }))
        summary = "${seat_name(winner)} wins the match, totals p1 ${U64.to_str(at(totals, 0))}, p2 ${U64.to_str(at(totals, 1))} with 100 for the game and 25 per hand won; ${grade_of(scores, boxes, model.target, winner)}"
        ended = log(scored, summary)
        { ..ended, phase: "over", winner: winner, last_msg: "${note}. GAME ${summary}" }
    } else {
        redealt = deal({ ..scored, dealer: winner })
        { ..redealt, last_msg: "${note}. ${redealt.last_msg}; next hand: ${seat_name(redealt.turn)} to take or pass" }
    }
}

## Match grade from the winning margin as a share of the target, so every
## grade is reachable at any target: S >= 60%, A >= 40%, B >= 25%, C >= 10%.
grade_of : List(U64), List(U64), U64, U64 -> Str
grade_of = |scores, boxes, target, winner| {
    margin = if at(scores, winner) >= at(scores, 1 - winner) { at(scores, winner) - at(scores, 1 - winner) } else { 0 }
    pct = if target == 0 { 0 } else { margin * 100 / target }
    letter = if pct >= 60 { "S" } else if pct >= 40 { "A" } else if pct >= 25 { "B" } else if pct >= 10 { "C" } else { "D" }
    "GRADE: ${letter} - margin ${U64.to_str(margin)} to target ${U64.to_str(target)}, ${U64.to_str(at(boxes, winner))} hands won by ${seat_name(winner)}"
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
        cost = if List.contains(free, c) { 0 } else { value(c) }
        base = { dead: skip.dead + cost, melds: skip.melds, loose: List.prepend(skip.loose, c) }
        holding = List.keep_if(candidates(sorted), |m| List.contains(m, c))
        List.fold(holding, base, |acc, m| {
            sub = when_first(List.keep_if(sorted, |x| !List.contains(m, x)), free)
            if sub.dead < acc.dead { { dead: sub.dead, melds: List.prepend(sub.melds, m), loose: sub.loose } } else { acc }
        })
    }
}

## Every set and run that can be made from `cards`, which are sorted.
candidates : List(U64) -> List(List(U64))
candidates = |cards| {
    groups = List.fold(RocList.indices(13), [], |acc, r| {
        same = List.keep_if(cards, |c| rank(c) == r)
        n = List.len(same)
        if n == 4 {
            List.append(List.concat(acc, List.map(RocList.indices(4), |i| drop_index(same, i))), same)
        } else if n == 3 {
            List.append(acc, same)
        } else {
            acc
        }
    })
    runs = List.fold(RocList.indices(4), [], |acc, st| List.concat(acc, runs_in(List.keep_if(cards, |c| suit(c) == st))))
    List.concat(groups, runs)
}

## The runs of three or more in one suit's sorted cards.
runs_in : List(U64) -> List(List(U64))
runs_in = |suited| {
    n = List.len(suited)
    List.fold(RocList.indices(n), [], |acc, i| {
        List.fold(RocList.indices(n), acc, |inner, k| {
            len = k + 1
            if len < 3 or i + len > n {
                inner
            } else {
                part = List.sublist(suited, { start: i, len: len })
                low = rank(List.first(part) ?? 0)
                steady = List.all(RocList.indices(len), |j| rank(at(part, j)) == low + j)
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
        rank(card) == rank(head) and !List.contains(meld, card)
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
        idx = List.fold(RocList.indices(List.len(acc.melds)), 99, |found, i| if found == 99 and fits(list_at(acc.melds, i), c) { i } else { found })
        if idx == 99 {
            { ..acc, left: List.append(acc.left, c) }
        } else {
            { ..acc, melds: RocList.replace_at(acc.melds, idx, sort_cards(List.append(list_at(acc.melds, idx), c))), laid: List.append(acc.laid, c) }
        }
    })
    if List.len(step.left) == List.len(loose) { step } else { lay(step.melds, step.left, step.laid) }
}

melds_text : List(List(U64)) -> Str
melds_text = |melds| if List.is_empty(melds) { "no melds" } else { Str.join_with(List.map(melds, |m| "[${deck_text(m)}]"), " ") }

loose_text : List(U64) -> Str
loose_text = |loose| if List.is_empty(loose) { ", no deadwood" } else { ", deadwood ${U64.to_str(points_of(loose))}: ${deck_text(loose)}" }

# --- Projection -----------------------------------------------------------------

## What the player to move may do, in plain words. The exact commands
## are the Buttons row; this line never names the best throw for free.
options : Model -> Str
options = |model| {
    if model.phase == "upcard" {
        "take ${card_name(top_discard(model))} or pass"
    } else if model.phase == "draw" and (model.passes == 2 or List.is_empty(model.discard)) {
        "draw from the stock"
    } else if model.phase == "draw" {
        "draw from the stock or take ${card_name(top_discard(model))}"
    } else {
        pick = best_throw(list_at(model.hands, model.turn), model.taken)
        held = if model.taken == no_card { "" } else { "; ${card_name(model.taken)} was just taken and cannot be thrown back" }
        if pick.dead == 0 {
            "gin is available (see Buttons), or discard a card${held}"
        } else if pick.dead <= 10 {
            "knock is available (see Buttons), or discard a card${held}"
        } else {
            "discard a card; knock needs deadwood 10 or less after the throw${held}"
        }
    }
}

needs : Model, U64 -> U64
needs = |model, seat| if at(model.scores, seat) >= model.target { 0 } else { model.target - at(model.scores, seat) }

race_text : Model -> Str
race_text = |model| {
    base = "p1 needs ${U64.to_str(needs(model, 0))}, p2 needs ${U64.to_str(needs(model, 1))}"
    if model.phase == "over" {
        "${base}; ${seat_name(model.winner)} reached ${U64.to_str(model.target)}"
    } else if needs(model, 0) <= 25 or needs(model, 1) <= 25 {
        "${base}; match point range: one gin or undercut (+25) can end it"
    } else if at(model.scores, 0) == at(model.scores, 1) {
        "${base}; level"
    } else if at(model.scores, 0) > at(model.scores, 1) {
        "${base}; p1 leads by ${U64.to_str(at(model.scores, 0) - at(model.scores, 1))}"
    } else {
        "${base}; p2 leads by ${U64.to_str(at(model.scores, 1) - at(model.scores, 0))}"
    }
}

phase_word : Str -> Str
phase_word = |phase| if phase == "upcard" { "take or pass the upcard" } else if phase == "draw" { "draw" } else { "discard" }

goal_line : Model, U64 -> Str
goal_line = |model, idx| {
    if model.phase == "over" {
        "GOAL: reached - ${seat_name(model.winner)} first to ${U64.to_str(model.target)}; new or solo restarts at this target"
    } else if idx < 2 {
        "GOAL: first to ${U64.to_str(model.target)} - you need ${U64.to_str(needs(model, idx))}, ${seat_name(1 - idx)} needs ${U64.to_str(needs(model, 1 - idx))}; knock at deadwood 10 or less, gin at 0 (+25), undercut +25"
    } else {
        "GOAL: first to ${U64.to_str(model.target)} - p1 needs ${U64.to_str(needs(model, 0))}, p2 needs ${U64.to_str(needs(model, 1))}; knock at deadwood 10 or less, gin at 0 (+25), undercut +25"
    }
}

## Live threats from public facts (scores, stock, the CPU rule) plus the
## viewer's own deadwood. Never a card from a hidden hand.
danger_line : Model, U64 -> Str
danger_line = |model, idx| {
    if model.phase == "over" {
        "DANGER: none - match over"
    } else {
        match_point = List.concat(
            if needs(model, 0) <= 25 { ["p1 needs ${U64.to_str(needs(model, 0))}: one gin or undercut can end it"] } else { [] },
            if needs(model, 1) <= 25 { ["p2 needs ${U64.to_str(needs(model, 1))}: one gin or undercut can end it"] } else { [] },
        )
        stock_note = if stock_left(model) <= 8 {
            ["stock ${U64.to_str(stock_left(model))}: wash at ${U64.to_str(wash_at)}, knock window closing"]
        } else if stock_left(model) <= 16 {
            ["stock ${U64.to_str(stock_left(model))}: late hand, knock thresholds rise"]
        } else {
            []
        }
        cpu_note = if model.cpu == 1 { ["CPU knocks at deadwood ${U64.to_str(cpu_knock_at(model))} or less"] } else { [] }
        own_note = if idx < 2 and idx == model.turn and model.phase == "discard" {
            ["knocking above deadwood 5 risks an undercut (+25 to the defender)"]
        } else if idx < 2 and best(list_at(model.hands, idx)).dead > 10 {
            ["your deadwood ${U64.to_str(best(list_at(model.hands, idx)).dead)} cannot knock yet"]
        } else {
            []
        }
        parts = List.concat(List.concat(match_point, stock_note), List.concat(cpu_note, own_note))
        if List.is_empty(parts) {
            "DANGER: low - stock ${U64.to_str(stock_left(model))}, no one in match-point range"
        } else {
            "DANGER: ${Str.join_with(parts, "; ")}"
        }
    }
}

## The state-aware Buttons row: every label is an exact typed command and
## only legal moves are offered, so a button deck, the text box and a
## terminal all drive the identical update. In the discard phase every
## throwable card gets its own `discard <card>` button (button-only play
## needs no oracle), plus the knock/gin button when one is legal.
buttons_line : Model, Str -> Str
buttons_line = |model, viewer| {
    idx = if viewer == "solo" { 0 } else { seat_index(viewer) }
    labels = if model.phase == "over" {
        ["new", "solo", "duo", "help"]
    } else if idx >= 2 {
        if model.cpu == 1 { ["as solo", "hint", "help"] } else { ["as p1", "as p2", "hint", "help"] }
    } else if idx != model.turn {
        if model.cpu == 1 and viewer == "solo" { ["wait", "hint", "help"] } else if model.cpu == 1 { ["as solo", "hint", "help"] } else { ["as ${seat_name(model.turn)}", "hint", "help"] }
    } else if model.phase == "upcard" {
        ["take", "pass", "hint", "help"]
    } else if model.phase == "draw" and (model.passes == 2 or List.is_empty(model.discard)) {
        ["draw", "hint", "help"]
    } else if model.phase == "draw" {
        ["draw", "take", "hint", "help"]
    } else {
        hand = list_at(model.hands, idx)
        pick = best_throw(hand, model.taken)
        throws = List.map(List.keep_if(hand, |c| c != model.taken), |c| "discard ${card_name(c)}")
        ending = if pick.dead == 0 { ["gin ${card_name(pick.card)}"] } else if pick.dead <= 10 { ["knock ${card_name(pick.card)}"] } else { [] }
        List.concat(List.concat(throws, ending), ["hint", "help"])
    }
    "Buttons: ${Str.join_with(labels, " | ")}"
}

## The lines one viewer may see: only that player's own hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = if viewer == "solo" { 0 } else { seat_index(viewer) }
    top = if List.is_empty(model.discard) { "empty" } else { "top ${card_name(top_discard(model))}" }
    head = [
        "hand ${U64.to_str(model.hand_no)} of a match to ${U64.to_str(model.target)}, dealt by ${seat_name(model.dealer)}",
        "scores: p1 ${U64.to_str(at(model.scores, 0))} (${U64.to_str(at(model.boxes, 0))} hands won), p2 ${U64.to_str(at(model.scores, 1))} (${U64.to_str(at(model.boxes, 1))} hands won); race: ${race_text(model)}",
        "stock ${U64.to_str(stock_left(model))} cards; discard pile ${U64.to_str(List.len(model.discard))} cards, ${top}",
        goal_line(model, idx),
        danger_line(model, idx),
    ]
    grade = if model.phase == "over" { [grade_of(model.scores, model.boxes, model.target, model.winner)] } else { [] }
    own = if idx >= 2 or model.phase == "over" {
        []
    } else {
        hand = list_at(model.hands, idx)
        a = best(hand)
        ["your hand: ${deck_text(hand)}", "your melds: ${melds_text(a.melds)}${loose_text(a.loose)}"]
    }
    others = List.keep_if(RocList.indices(2), |s| s != idx)
    counts = List.map(others, |s| "${seat_name(s)} holds ${U64.to_str(List.len(list_at(model.hands, s)))} cards")
    turn = if model.phase == "over" {
        "match over: ${seat_name(model.winner)} wins - new rematch, solo vs CPU, duo hotseat"
    } else if idx == model.turn {
        "your turn: ${options(model)}"
    } else if viewer == "solo" {
        "CPU p2 to ${phase_word(model.phase)} - wait lets it move"
    } else if model.cpu == 1 {
        "CPU p2 to ${phase_word(model.phase)} - as solo to let it move"
    } else {
        "waiting for ${seat_name(model.turn)} to ${phase_word(model.phase)} - as ${seat_name(model.turn)} to play that seat"
    }
    List.append(List.append(List.concat(List.concat(List.concat(head, grade), own), counts), turn), buttons_line(model, viewer))
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase == "over" { "winner=${seat_name(model.winner)}" } else { "turn=${seat_name(model.turn)}" }
    "GIN viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} scores=${U64.to_str(at(model.scores, 0))}-${U64.to_str(at(model.scores, 1))} stock=${U64.to_str(stock_left(model))}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title: "Gin Rummy", app_id: "gin-rummy", viewer: model.viewer, message: model.last_msg, table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records carry only public facts: hand sizes, the discard pile, the stock
## count, the scores and the journal, whose reveal comes after a hand ends.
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
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "cpu", value: num(model.cpu) },
    { key: "hints_used", value: num(model.hints) },
    { key: "grade", value: RocJson.String(if model.phase == "over" { grade_of(model.scores, model.boxes, model.target, model.winner) } else { "" }) },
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
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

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
    { key: "cpu", value: num(model.cpu) },
    { key: "hints", value: num(model.hints) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore rebuilds the deck from the seed and hand number and refuses a
## snapshot whose hands and discard pile are not exactly the cards dealt and
## drawn so far, each once.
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
        if RocJson.get_string_or(obj, "v", "") != "GIN1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            target = RocJson.get_u64_or(obj, "target", 0)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            dealer = RocJson.get_u64_or(obj, "dealer", 9)
            used = RocJson.get_u64_or(obj, "used", 99)
            phase = RocJson.get_string_or(obj, "phase", "")
            passes = RocJson.get_u64_or(obj, "passes", 9)
            turn = RocJson.get_u64_or(obj, "turn", 9)
            taken = RocJson.get_u64_or(obj, "taken", 99)
            winner = RocJson.get_u64_or(obj, "winner", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            # Additive fields: legacy GIN1 snapshots have no cpu/hints, so
            # derive the CPU seat from the viewer and refill the hint.
            cpu = RocJson.get_u64_or(obj, "cpu", if viewer == "solo" { 1 } else { 0 })
            hints = RocJson.get_u64_or(obj, "hints", 0)
            hands = List.map(RocJson.get_array_or(obj, "hands", []), |v| cards_in(RocJson.as_string_or(v, "")))
            discard = cards_in(RocJson.get_string_or(obj, "discard", ""))
            scores = List.map(RocJson.get_array_or(obj, "scores", []), json_num)
            boxes = List.map(RocJson.get_array_or(obj, "boxes", []), json_num)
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
                cards_ok = List.len(held) == List.len(dealt) and distinct(held) == List.len(held) and List.all(held, |c| List.contains(dealt, c))
                sizes_ok = if phase == "discard" { mover == 11 and waiter == 10 } else if phase == "over" { mover + waiter >= 20 } else { mover == 10 and waiter == 10 }
                taken_ok = taken == no_card or (phase == "discard" and List.contains(list_at(hands, turn), taken))
                scores_ok = if phase == "over" { winner < 2 and at(scores, winner) >= target and at(scores, 1 - winner) < target } else { List.all(scores, |s| s < target) }
                # Scores must be earnable from the hands won: each hand won
                # scores at least 1 and at most 125 (gin plus all deadwood),
                # and no more hands are won than have been dealt.
                boxes_ok = List.all(RocList.indices(2), |s| at(scores, s) >= at(boxes, s) and at(scores, s) <= 125 * at(boxes, s))
                    and (if phase == "over" { at(boxes, 0) + at(boxes, 1) <= hand_no and winner < 2 and at(boxes, winner) >= 1 } else { at(boxes, 0) + at(boxes, 1) < hand_no })
                phase_ok = if phase == "upcard" {
                    passes <= 1 and used == 0 and turn == (if passes == 0 { 1 - dealer } else { dealer })
                } else if phase == "draw" {
                    passes == 3 or (passes == 2 and used == 0 and turn == 1 - dealer)
                } else if phase == "discard" {
                    passes != 2
                } else {
                    passes <= 3
                }
                cpu_ok = cpu <= 1 and hints <= 1 and !(cpu == 1 and viewer == "p2") and !(cpu == 0 and viewer == "solo")
                if !cards_ok or !sizes_ok or !taken_ok or !scores_ok or !boxes_ok or !phase_ok or !cpu_ok {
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
                        viewer: if seat_index(viewer) < 2 or viewer == "spectator" or viewer == "solo" { viewer } else { "p1" },
                        cpu: cpu,
                        hints: hints,
                        journal: Panel.journal_read(obj, max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY gin-rummy")),
                        difficulty: "normal",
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
card_name = |card| if card >= 52 { "none" } else { Cards.name_in(card, rank_chars, suit_chars) }

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

## `QS`, `10h`, `ah`: a rank then a suit, either case. 52 when it is not one.
parse_card : Str -> U64
parse_card = |text| Cards.parse_in(text, rank_chars, suit_chars) ?? no_card

## The cards named in `text`, skipping anything that is not a card.
cards_in : Str -> List(U64)
cards_in = |text| List.keep_if(List.map(List.keep_if(Str.split_on(text, " "), |w| w != ""), parse_card), |c| c < 52)

sort_cards : List(U64) -> List(U64)
sort_cards = |cards| List.keep_if(RocList.indices(52), |c| List.contains(cards, c))

without : List(U64), U64 -> List(U64)
without = |cards, card| List.keep_if(cards, |c| c != card)

distinct : List(U64) -> U64
distinct = |cards| List.len(List.fold(cards, [], |acc, c| if List.contains(acc, c) { acc } else { List.append(acc, c) }))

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

expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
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
    stolen = { ..took, hands: RocList.replace_at(took.hands, 1, RocList.replace_at(list_at(took.hands, 1), 0, at(took.deck, 40))) }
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

## A human turn against the CPU: pass the upcard, draw, throw the best
## card (knocking when able). The CPU replies inside each update.
solo_step : Model -> Model
solo_step = |model| {
    if model.phase == "upcard" {
        update(model, 1, "pass")
    } else if model.phase == "draw" {
        update(model, 1, "draw")
    } else {
        pick = best_throw(list_at(model.hands, 0), model.taken)
        update(model, 1, "${throw_verb(pick.dead)} ${card_name(pick.card)}")
    }
}

autoplay_solo : Model, U64 -> Model
autoplay_solo = |model, n| if n == 0 or model.phase == "over" { model } else { autoplay_solo(solo_step(model), n - 1) }

# Buttons and text aliases canonicalise to the same command and model.
expect {
    m = init(7)
    run(m, ["[Take]"]) == run(m, ["take"])
    and run(m, ["TAKE"]) == run(m, ["take"])
    and run(m, ["Take"]) == run(m, ["take"])
    and run(m, ["grab"]) == run(m, ["take"])
    and run(m, ["skip"]) == run(m, ["pass"])
    and run(m, ["[New]"]) == run(m, ["again"])
    and run(m, ["next"]) == run(m, ["new"])
    and run(m, ["cpu 7 100"]) == run(m, ["solo 7 100"])
    and run(m, ["[Hint]"]) == run(m, ["hint"])
}

# A throw must name its card: no bare auto-best oracle. The Buttons row
# spells the exact command out instead, and a named non-card is refused.
expect {
    gin_hand = table("AC 2C 3C 7H 7S 7D 9S TS JS QS KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H")
    knock_hand = table("AC 2C 3C 7H 7S 7D 9S TS JS 2D KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H")
    Str.starts_with(run(gin_hand, ["gin"]).last_msg, "ERROR: name_a_card gin")
    and Str.starts_with(run(knock_hand, ["knock"]).last_msg, "ERROR: name_a_card knock")
    and Str.starts_with(run(knock_hand, ["discard"]).last_msg, "ERROR: name_a_card discard")
    and List.contains(buttons_of(gin_hand, "p1"), "gin KH")
    and List.contains(buttons_of(knock_hand, "p1"), "knock KH")
    and List.contains(buttons_of(knock_hand, "p1"), "discard AC")
    and run(knock_hand, ["discard ZZ"]).last_msg == "ERROR: unknown_card"
}

# Guidance at the decision point: own melds, GOAL and DANGER lines and the
# Buttons row, but no free best-throw oracle; the hint names the throw
# once per hand and is then spent.
expect {
    m = table("AC 2C 3C 7H 7S 7D 9S TS JS 2D KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H")
    lines = projection(m, "p1")
    hinted = run(m, ["hint"])
    !List.any(lines, |l| Str.contains(l, "best throw"))
    and List.any(lines, |l| Str.starts_with(l, "GOAL: first to 100 - you need 100, p2 needs 100"))
    and List.any(lines, |l| Str.starts_with(l, "DANGER:"))
    and List.any(lines, |l| Str.starts_with(l, "Buttons: discard AC"))
    and List.any(lines, |l| Str.contains(l, "race: p1 needs 100, p2 needs 100"))
    and Str.contains(hinted.last_msg, "HINT knock KH leaves deadwood 2")
    and hinted.hints == 1
    and run(hinted, ["hint"]).last_msg == "ERROR: hint_spent_this_hand"
    and List.any(projection({ ..m, scores: [90, 40], boxes: [4, 2] }, "p1"), |l| Str.contains(l, "p1 needs 10, p2 needs 60; match point"))
    and List.any(projection({ ..m, scores: [90, 40], boxes: [4, 2] }, "p1"), |l| Str.contains(l, "DANGER: p1 needs 10"))
}

# Solo: the CPU replies inside the human's update, so at rest it is the
# human to act, and the solo seat survives a snapshot round-trip.
expect {
    m = run(init(7), ["solo 7 100"])
    after = run(m, ["pass"])
    m.viewer == "solo"
    and m.turn == 0
    and after.turn == 0
    and after.phase != "over"
    and Str.contains(after.last_msg, "CPU:")
    and restore(snapshot(after)) == after
    and List.any(projection(after, "solo"), |l| Str.starts_with(l, "your hand:"))
}

# The CPU takes a top discard only when it cuts its deadwood, and knocks
# earlier as the stock runs down.
expect {
    base = table("4C 5C 9D 9H QD QH 3S 4S 6D 8H", "AC 2C 7H 7S 7D 9S TS JS 2D KH")
    eager = { ..base, phase: "draw", turn: 1, discard: [parse_card("3C")] }
    refuses = { ..base, phase: "draw", turn: 1, discard: [parse_card("QD")] }
    cpu_wants_top(eager)
    and !cpu_wants_top(refuses)
    and cpu_knock_at({ ..base, used: 0 }) == 5
    and cpu_knock_at({ ..base, used: 29 }) == 10
    and cpu_knock_at({ ..base, used: 0, scores: [0, 96], boxes: [0, 4] }) == 10
    and cpu_knock_at({ ..base, used: 0, scores: [92, 0], boxes: [4, 0] }) == 7
    and cpu_throw({ ..table("4C 5C 9D 9H QD QH 3S 4S 6D 8H", "AC 2C 3C 7H 7S 7D 9S TS 4D KH QD"), discard: cards_in("KS QH") }).card == parse_card("KH")
}

# Terminal route in solo: a whole match against the CPU ends, survives a
# save, shows the grade and the exact rematch Buttons row, and the `new`
# button deals a fresh match at the same target and viewer.
expect {
    final = autoplay_solo(run(init(3), ["solo 11 30"]), 1500)
    fresh = run(final, ["new"])
    final.phase == "over"
    and at(final.scores, final.winner) >= 30
    and restore(snapshot(final)) == final
    and List.last(projection(final, "solo")) == Ok("Buttons: new | solo | duo | help")
    and List.any(projection(final, "solo"), |l| Str.starts_with(l, "GRADE: "))
    and fresh.phase == "upcard"
    and fresh.scores == [0, 0]
    and fresh.hand_no == 1
    and fresh.viewer == "solo"
    and fresh.cpu == 1
    and fresh.target == 30
    and fresh.seed != final.seed + 1
}

## The labels on the Buttons row of a projection, verbatim.
buttons_of : Model, Str -> List(Str)
buttons_of = |model, viewer| {
    line = List.last(projection(model, viewer)) ?? ""
    body = List.get(Str.split_on(line, "Buttons: "), 1) ?? ""
    Str.split_on(body, " | ")
}

## One solo turn chosen only from the Buttons row: pass the upcard, draw
## from the stock, then press the throw button for the best card.
button_step : Model -> Model
button_step = |model| {
    labels = buttons_of(model, "solo")
    pick = best_throw(list_at(model.hands, 0), model.taken)
    wanted = if model.phase == "upcard" {
        "pass"
    } else if model.phase == "draw" {
        "draw"
    } else {
        "${throw_verb(pick.dead)} ${card_name(pick.card)}"
    }
    update(model, 1, if List.contains(labels, wanted) { wanted } else { List.first(labels) ?? "help" })
}

autoplay_buttons : Model, U64 -> Model
autoplay_buttons = |model, n| if n == 0 or model.phase == "over" { model } else { autoplay_buttons(button_step(model), n - 1) }

## A legacy GIN1 snapshot: the current format without the additive
## cpu/hints keys.
legacy_snapshot : Model -> Str
legacy_snapshot = |model| RocJson.encode_or(RocJson.Object([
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
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

# The Buttons row is state-aware, offers only legal exact commands, and
# every label drives the update without an unknown-command error.
expect {
    m = init(7)
    both_passed = run(m, ["pass", "as p2", "pass", "as p1"])
    no_knock = table("AC 2C 3C 7H 7S 7D 9S 2D 4H KH JD", "4C 5C 9D 9H QD QH 3S 4S 6D 8H")
    buttons_of(m, "p1") == ["take", "pass", "hint", "help"]
    and buttons_of(both_passed, "p1") == ["draw", "hint", "help"]
    and buttons_of(m, "spectator") == ["as p1", "as p2", "hint", "help"]
    and buttons_of(run(m, ["pass"]), "p1") == ["as p2", "hint", "help"]
    and !List.any(buttons_of(no_knock, "p1"), |b| Str.starts_with(b, "knock") or Str.starts_with(b, "gin"))
    and List.len(List.keep_if(buttons_of(no_knock, "p1"), |b| Str.starts_with(b, "discard "))) == 11
    and List.all(buttons_of(m, "p1"), |b| !Str.contains(run(m, [b]).last_msg, "unknown_command"))
    and List.all(buttons_of(no_knock, "p1"), |b| !Str.contains(run(no_knock, [b]).last_msg, "ERROR:"))
}

# Button-only play to completion: a whole solo match from the Buttons row,
# plus constructed endgames pressed to a win and to a loss.
expect {
    final = autoplay_buttons(run(init(3), ["solo 11 30"]), 1500)
    win_table = { ..table("AC 2C 3C 7H 7S 7D 9S TS JS QS KH", "4C 5C 9D 9H QD QH 3S 4S 6D 8H"), scores: [10, 0], boxes: [1, 0] }
    lose_table = { ..table("AC 2C 3C 7H 7S 7D 9S TS JS 9D KH", "4D 5D 6D 8C 8H 8S QC QD QS 5H"), scores: [0, 80], boxes: [0, 3] }
    won = run(win_table, ["gin KH"])
    lost = run(lose_table, ["knock KH"])
    final.phase == "over"
    and List.contains(buttons_of(win_table, "p1"), "gin KH")
    and won.phase == "over" and won.winner == 0
    and List.contains(buttons_of(lose_table, "p1"), "knock KH")
    and lost.phase == "over" and lost.winner == 1
    and Str.contains(lost.last_msg, "UNDERCUT p2 scores 29")
    and List.any(projection(lost, "p1"), |l| Str.starts_with(l, "GRADE: "))
}

# The CPU hand cannot be peeked: `as p2` is refused in a CPU match, `duo`
# ends that match, and `as solo` cannot resume a hotseat match. `wait`
# nudges a CPU turn that is somehow still pending.
expect {
    solo = run(init(7), ["solo 7 100"])
    peeked = run(solo, ["as p2"])
    hotseat = run(solo, ["duo", "as p2"])
    pending = { ..solo, phase: "draw", turn: 1, passes: 3 }
    peeked.last_msg == "ERROR: cpu_hand_hidden"
    and peeked.viewer == "solo"
    and hotseat.viewer == "p2"
    and run(hotseat, ["as solo"]).last_msg == "ERROR: solo_starts_a_new_match use solo"
    and buttons_of(pending, "solo") == ["wait", "hint", "help"]
    and buttons_of(pending, "p1") == ["as solo", "hint", "help"]
    and run(pending, ["wait"]).turn == 0
    and run(solo, ["as spectator", "new"]).cpu == 1
    and run(solo, ["as p1", "new"]).cpu == 1
}

# Invalid input is answered, not swallowed, and a restart keeps the setup.
expect {
    m = run(init(3), ["new 7 30"])
    run(m, [""]).last_msg == "ERROR: empty_command"
    and Str.starts_with(run(m, ["take KH"]).last_msg, "ERROR: unexpected_argument")
    and Str.starts_with(run(m, ["discard KH QD"]).last_msg, "ERROR: unexpected_argument")
    and Str.starts_with(run(m, ["as"]).last_msg, "ERROR: usage")
    and run(m, ["new 9"]).target == 30
    and run(m, ["solo 9"]).target == 30
    and run(m, ["new"]).seed != 8
    and run(m, ["new"]).target == 30
}

# Legacy snapshots restore with derived cpu/hints; forged scores, boxes
# or a CPU-seat viewer are refused.
expect {
    duo = init(7)
    solo = run(init(7), ["solo 7 100"])
    forged_score = { ..duo, scores: [99, 0] }
    forged_viewer = { ..solo, viewer: "p2" }
    restore(legacy_snapshot(duo)) == duo
    and restore(legacy_snapshot(solo)) == solo
    and restore(snapshot(forged_score)) == init(0)
    and restore(snapshot(forged_viewer)) == init(0)
}

# Every grade is reachable at target 100.
expect {
    Str.starts_with(grade_of([160, 0], [2, 0], 100, 0), "GRADE: S")
    and Str.starts_with(grade_of([100, 95], [3, 3], 100, 0), "GRADE: D")
    and Str.starts_with(grade_of([100, 55], [3, 2], 100, 0), "GRADE: A")
    and Str.starts_with(grade_of([100, 70], [3, 2], 100, 0), "GRADE: B")
    and Str.starts_with(grade_of([100, 85], [3, 2], 100, 0), "GRADE: C")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
