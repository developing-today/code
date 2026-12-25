import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Sha256
import cards.Cards
import kit.Panel

## hearts: four-seat Hearts with per-viewer hands, a committed shuffle and a
## post-hand reveal journal.
##
## Hidden-information game suite (#21455). Pure and deterministic: the deck
## is shuffled from the match seed and the hand number, never from a clock,
## so the same commands give the same game on every platform.
##
## - Seats `n`, `e`, `s` and `w` play clockwise. Each hand passes three
##   cards left, then right, then across, then holds, and repeats.
## - The holder of the two of clubs leads it to the first trick. Players
##   follow suit when they can, the first trick takes no hearts and no queen
##   of spades unless a hand holds nothing else, and hearts cannot be led
##   until one has been played, unless the leader holds only hearts.
## - Each heart is a point and the queen of spades is 13. A seat that takes
##   all 26 shoots the moon and every other seat takes 26 instead. The match
##   ends when a seat reaches the target (100 by default), and the lowest
##   score wins.
## - `solo` (or `cpu on`) makes e, s and w CPU opponents and you seat n:
##   they pass and play inside the same update until your turn, deciding
##   from their own hand and the public trick only. `hint` suggests a pass
##   or a play, `auto` makes that move for you, a bare card (`QS`) plays
##   it, `next` rematches at seed + 1 once the match is over and `reset`
##   replays the same deal; both keep the target and the CPU setting.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand and the cards it passed and received; a
##   spectator sees no hand. Other hands appear only as card counts, and
##   records carry no hidden card.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck, every original hand and every pass, and
##   checks the deck against the commitment.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    target : U64,
    hand_no : U64,
    deck : List(U64),
    commit : Str,
    hands : List(List(U64)),
    dealt : List(List(U64)),
    passed : List(List(U64)),
    phase : Str,
    turn : U64,
    trick : List(Play),
    last_trick : List(Play),
    last_winner : U64,
    tricks : U64,
    broken : Bool,
    taken : List(U64),
    scores : List(U64),
    winners : List(U64),
    viewer : Str,
    cpu : Bool,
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
seat_names = ["n", "e", "s", "w"]

two_of_clubs : U64
two_of_clubs = 0

queen_of_spades : U64
queen_of_spades = 36

default_target : U64
default_target = 100

max_journal : U64
max_journal = 200

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, default_target, "n", Bool.False)

new_match : U64, U64, Str, Bool -> Model
new_match = |seed, target, viewer, cpu| {
    blank = {
        seed: seed,
        target: target,
        hand_no: 0,
        deck: [],
        commit: "",
        hands: [[], [], [], []],
        dealt: [[], [], [], []],
        passed: [[], [], [], []],
        phase: "pass",
        turn: 0,
        trick: [],
        last_trick: [],
        last_winner: 0,
        tricks: 0,
        broken: Bool.False,
        taken: [0, 0, 0, 0],
        scores: [0, 0, 0, 0],
        winners: [],
        viewer: viewer,
        cpu: cpu,
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Dealing -----------------------------------------------------------------

## The 52 cards in the seeded order for one hand.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 7)).deck

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| Sha256.hash_bytes(Str.to_utf8("hearts hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## Deal the next hand: card `k` of the shuffled deck goes to seat `k % 4`.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    hands = List.map(RocList.indices(4), |s| sort_cards(List.map(List.keep_if(RocList.indices(52), |k| k % 4 == s), |k| List.get(deck, k) ?? 0)))
    commit = commitment(hand_no, deck)
    base = {
        ..model,
        hand_no: hand_no,
        deck: deck,
        commit: commit,
        hands: hands,
        dealt: hands,
        passed: [[], [], [], []],
        trick: [],
        tricks: 0,
        broken: Bool.False,
        taken: [0, 0, 0, 0],
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt, deck commitment ${commit}")
    if pass_offset(hand_no) == 0 {
        start_play({ ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} hold, no pass" })
    } else {
        { ..logged, phase: "pass", last_msg: "DEAL hand ${U64.to_str(hand_no)} pass 3 ${pass_word(hand_no)}" }
    }
}

## Seats to the left a hand's passes go: left 1, right 3, across 2, hold 0.
pass_offset : U64 -> U64
pass_offset = |hand_no| {
    step = (hand_no + 3) % 4
    if step == 0 { 1 } else if step == 1 { 3 } else if step == 2 { 2 } else { 0 }
}

pass_word : U64 -> Str
pass_word = |hand_no| {
    offset = pass_offset(hand_no)
    if offset == 1 { "left" } else if offset == 3 { "right" } else if offset == 2 { "across" } else { "hold" }
}

start_play : Model -> Model
start_play = |model| {
    leader = holder_of(model, two_of_clubs)
    started = { ..model, phase: "play", turn: leader }
    { ..started, last_msg: Str.concat(model.last_msg, " PLAY ${seat_name(leader)} leads 2C") }
}

holder_of : Model, U64 -> U64
holder_of = |model, card| List.fold(RocList.indices(4), 0, |found, s| if List.contains(hand_of(model, s), card) { s } else { found })

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    bare_card = parse_card(cmd.command) < 52 and List.is_empty(cmd.args)
    acted = bare_card or List.any(["pass", "play", "solo", "cpu", "auto", "next", "reset", "rematch", "restart", "new"], |c| c == cmd.command)
    moved = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "pass" => handle_pass(model, cmd.args)
        "play" => handle_play(model, arg(cmd.args, 0))
        "new" => handle_new(model, cmd.args)
        "solo" => handle_cpu(model, "on")
        "cpu" => handle_cpu(model, arg(cmd.args, 0))
        "hint" => handle_hint(model)
        "auto" => handle_auto(model)
        "next" => handle_next(model)
        "reset" => handle_reset(model)
        "rematch" => handle_reset(model)
        "restart" => handle_reset(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE hearts" }
        _ => if bare_card { handle_play(model, cmd.command) } else { { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" } }
    }
    # CPU opponents answer inside the same update, until it is seat n
    # again (its pass or its play) or the match is over.
    next = if moved.cpu and acted { run_cpu(moved, 400) } else { moved }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: [Solo] cpu opponents (you are n) | [Hint] suggest a move | [Auto] make the suggested move | pass <card> <card> <card> | play <card> or just <card> | as n|e|s|w|spectator | [Next] rematch after match over | [Reset] replay this deal | new <seed> [target] | quit. Lowest score wins; hearts=1, QS=13. Cards: 2C, 10D or TD, QS, AH"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if model.cpu and who != "n" {
        { ..model, last_msg: "ERROR: cpu_mode_you_are_n (cpu off for hotseat)" }
    } else if List.any(seat_names, |n| n == who) or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = RocText.digits_u64_or(arg(args, 0), 12, 0)
    target = if List.len(args) >= 2 { RocText.digits_u64_or(arg(args, 1), 12, 0) } else { default_target }
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else if target < 1 or target > 1000 {
        { ..model, last_msg: "ERROR: invalid_target" }
    } else {
        fresh = new_match(seed % 1000000007, target, if model.cpu { "n" } else { model.viewer }, model.cpu)
        { ..fresh, last_msg: "NEW match target=${U64.to_str(target)} ${fresh.last_msg}" }
    }
}

handle_cpu : Model, Str -> Model
handle_cpu = |model, arg_text| {
    if arg_text == "on" {
        { ..model, cpu: Bool.True, viewer: "n", last_msg: "SOLO cpu opponents e/s/w, you are n" }
    } else if arg_text == "off" {
        { ..model, cpu: Bool.False, last_msg: "CPU off, hotseat" }
    } else {
        { ..model, last_msg: "ERROR: cpu_must_be_on_or_off" }
    }
}

## After the match: a fresh match at seed + 1, same target and CPU setting.
handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "over" {
        { ..model, last_msg: "ERROR: game_not_over" }
    } else {
        seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
        fresh = new_match(seed, model.target, if model.cpu { "n" } else { model.viewer }, model.cpu)
        { ..fresh, steps: model.steps, last_msg: "NEXT match seed=${U64.to_str(seed)} target=${U64.to_str(model.target)} ${fresh.last_msg}" }
    }
}

## Replay the same deal: same seed, target, viewer and CPU setting.
handle_reset : Model -> Model
handle_reset = |model| {
    fresh = new_match(model.seed, model.target, if model.cpu { "n" } else { model.viewer }, model.cpu)
    { ..fresh, steps: model.steps, last_msg: "RESET match target=${U64.to_str(model.target)} ${fresh.last_msg}" }
}

## A suggested move for the viewing seat, from its own hand and the
## public trick only (the same judgement the CPU seats use).
handle_hint : Model -> Model
handle_hint = |model| {
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) =>
            if model.phase == "over" {
                { ..model, last_msg: "HINT match over: [Next] rematch or [Reset] replay" }
            } else if model.phase == "pass" {
                if List.is_empty(list_at(model.passed, seat)) {
                    { ..model, last_msg: "HINT pass ${deck_text(cpu_pass_cards(model, seat))} (shed the danger cards) or [Auto]" }
                } else {
                    { ..model, last_msg: "HINT you passed; waiting for the others" }
                }
            } else if seat != model.turn {
                { ..model, last_msg: "HINT wait: ${seat_name(model.turn)} to play" }
            } else {
                card = cpu_pick(model, seat)
                reason = match List.first(model.trick) {
                    Err(_) => "lead low and safe"
                    Ok(lead) => if suit(card) != suit(lead.card) { "you are void: dump a danger card" } else { "follow suit, ducking under the winner if you can" }
                }
                { ..model, last_msg: "HINT play ${card_name(card)} (${reason}) or [Auto]" }
            }
    }
}

## Make the suggested move for the viewing seat.
handle_auto : Model -> Model
handle_auto = |model| {
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) =>
            if model.phase == "over" {
                { ..model, last_msg: "ERROR: match_over_use_next" }
            } else if model.phase == "pass" {
                if List.is_empty(list_at(model.passed, seat)) {
                    moved = apply_pass(model, seat, cpu_pass_cards(model, seat))
                    { ..moved, last_msg: "AUTO ${moved.last_msg}" }
                } else {
                    { ..model, last_msg: "ERROR: already_passed" }
                }
            } else if seat != model.turn {
                { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
            } else {
                moved = apply_play(model, seat, cpu_pick(model, seat))
                { ..moved, last_msg: "AUTO ${moved.last_msg}" }
            }
    }
}

## The seat the viewer acts for, or the reason it cannot act.
acting_seat : Model -> Try(U64, [NotASeat])
acting_seat = |model| {
    idx = seat_index(model.viewer)
    if idx < 4 { Ok(idx) } else { Err(NotASeat) }
}

handle_pass : Model, List(Str) -> Model
handle_pass = |model, args| {
    cards = List.map(args, parse_card)
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) => {
            hand = hand_of(model, seat)
            if model.phase != "pass" {
                { ..model, last_msg: "ERROR: not_passing" }
            } else if !List.is_empty(list_at(model.passed, seat)) {
                { ..model, last_msg: "ERROR: already_passed" }
            } else if List.len(cards) != 3 or List.any(cards, |c| c >= 52) {
                { ..model, last_msg: "ERROR: pass_three_cards" }
            } else if !List.all(cards, |c| List.contains(hand, c)) {
                { ..model, last_msg: "ERROR: not_in_hand" }
            } else if distinct(cards) != 3 {
                { ..model, last_msg: "ERROR: duplicate_card" }
            } else {
                apply_pass(model, seat, cards)
            }
        }
    }
}

## Record one seat's pass (already validated); exchange once all four are in.
apply_pass : Model, U64, List(U64) -> Model
apply_pass = |model, seat, cards| {
    chosen = sort_cards(cards)
    after = log({ ..model, passed: RocList.replace_at(model.passed, seat, chosen) }, "${seat_name(seat)} passed 3 cards ${pass_word(model.hand_no)}")
    if List.all(after.passed, |p| List.len(p) == 3) {
        exchange({ ..after, last_msg: "PASSED ${seat_name(seat)} ALL" })
    } else {
        { ..after, last_msg: "PASSED ${seat_name(seat)} waiting=${U64.to_str(List.count_if(after.passed, |p| List.is_empty(p)))}" }
    }
}

## Move every seat's three cards to the seat the hand passes to.
exchange : Model -> Model
exchange = |model| {
    offset = pass_offset(model.hand_no)
    hands = List.map(RocList.indices(4), |s| {
        from = (s + 4 - offset) % 4
        kept = List.keep_if(hand_of(model, s), |c| !List.contains(list_at(model.passed, s), c))
        sort_cards(List.concat(kept, list_at(model.passed, from)))
    })
    start_play(log({ ..model, hands: hands }, "hand ${U64.to_str(model.hand_no)} cards passed ${pass_word(model.hand_no)}"))
}

## The cards `seat` received this hand.
received : Model, U64 -> List(U64)
received = |model, seat| {
    offset = pass_offset(model.hand_no)
    if offset == 0 or List.any(model.passed, |p| List.len(p) != 3) { [] } else { list_at(model.passed, (seat + 4 - offset) % 4) }
}

# --- Play ----------------------------------------------------------------------

## Why `seat` may not play `card` now, or `""`.
illegal : Model, U64, U64 -> Str
illegal = |model, seat, card| {
    hand = hand_of(model, seat)
    first_trick = model.tricks == 0
    if !List.contains(hand, card) {
        "not_in_hand"
    } else {
        match List.first(model.trick) {
            Err(_) =>
                if first_trick and card != two_of_clubs {
                    "lead_two_of_clubs"
                } else if suit(card) == 3 and !model.broken and List.any(hand, |c| suit(c) != 3) {
                    "hearts_not_broken"
                } else {
                    ""
                }
            Ok(lead) =>
                if suit(card) != suit(lead.card) and List.any(hand, |c| suit(c) == suit(lead.card)) {
                    "must_follow_suit"
                } else if first_trick and is_point(card) and List.any(hand, |c| !is_point(c)) {
                    "no_points_on_first_trick"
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
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) =>
            if model.phase != "play" {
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
                    apply_play(model, seat, card)
                }
            }
    }
}

## Play one card (already validated); finish the trick at four cards.
apply_play : Model, U64, U64 -> Model
apply_play = |model, seat, card| {
    played = {
        ..model,
        hands: RocList.replace_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
        trick: List.append(model.trick, { seat: seat, card: card }),
        broken: model.broken or suit(card) == 3,
        turn: (seat + 1) % 4,
        last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)}",
    }
    if List.len(played.trick) == 4 { finish_trick(played) } else { played }
}

finish_trick : Model -> Model
finish_trick = |model| {
    lead = List.first(model.trick) ?? { seat: 0, card: 0 }
    best = List.fold(model.trick, lead, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > rank(acc.card) { p } else { acc })
    points = List.fold(model.trick, 0, |acc, p| acc + card_points(p.card))
    winner = best.seat
    shown = Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")
    tricks = model.tricks + 1
    taken = RocList.replace_at(model.taken, winner, at(model.taken, winner) + points)
    after = log(
        { ..model, trick: [], last_trick: model.trick, last_winner: winner, tricks: tricks, taken: taken, turn: winner, last_msg: "TRICK ${U64.to_str(tricks)} ${seat_name(winner)} takes ${U64.to_str(points)}" },
        "trick ${U64.to_str(tricks)}: ${shown}; ${seat_name(winner)} takes ${U64.to_str(points)}",
    )
    if tricks == 13 { end_hand(after) } else { after }
}

## Score the hand, reveal it, and deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    moon = List.find_first(RocList.indices(4), |s| at(model.taken, s) == 26)
    adds = match moon {
        Ok(shooter) => List.map(RocList.indices(4), |s| if s == shooter { 0 } else { 26 })
        Err(_) => model.taken
    }
    scores = List.map(RocList.indices(4), |s| at(model.scores, s) + at(adds, s))
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    moon_note = match moon {
        Ok(shooter) => " ${seat_name(shooter)} shot the moon"
        Err(_) => ""
    }
    dealt_lines = List.map(RocList.indices(4), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}")
    pass_lines = if pass_offset(model.hand_no) == 0 { [] } else { List.map(RocList.indices(4), |s| "hand ${hand} reveal ${seat_name(s)} passed ${deck_text(list_at(model.passed, s))}") }
    revealed = List.fold(
        List.concat(List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], dealt_lines), pass_lines),
        model,
        |acc, line| log(acc, line),
    )
    score_text = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(at(scores, s))}"), " ")
    scored = log({ ..revealed, scores: scores }, "hand ${hand} scores ${score_text}${moon_note}")
    top = List.fold(scores, 0, |acc, s| if s > acc { s } else { acc })
    if top >= model.target {
        low = List.fold(scores, top, |acc, s| if s < acc { s } else { acc })
        winners = List.keep_if(RocList.indices(4), |s| at(scores, s) == low)
        names = Str.join_with(List.map(winners, seat_name), ",")
        over = log({ ..scored, phase: "over", winners: winners }, "match over, ${names} won with ${U64.to_str(low)}")
        { ..over, last_msg: "OVER ${names} won ${score_text} commitment ${check}${moon_note} [Next] rematch [Reset] replay" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}${moon_note}. ${next.last_msg}" }
    }
}

# --- CPU opponents -------------------------------------------------------------
#
# Fair play: a CPU seat decides from its own hand and the public trick,
# scores and broken flag only. It sheds the queen of spades, the ace and
# king of spades and high hearts in the pass; leads low; ducks under the
# current winner when following; and dumps the queen, then high hearts,
# when void in the suit led.

## How much a card is worth shedding in the pass. 38 is AS, 37 is KS.
pass_danger : U64 -> U64
pass_danger = |card| {
    if card == queen_of_spades {
        100
    } else if card == 38 {
        95
    } else if card == 37 {
        90
    } else if suit(card) == 3 {
        60 + rank(card)
    } else if suit(card) == 2 {
        20 + rank(card)
    } else {
        rank(card)
    }
}

## The three cards a CPU seat (or the hint) passes.
cpu_pass_cards : Model, U64 -> List(U64)
cpu_pass_cards = |model, seat| pick_pass(hand_of(model, seat), [])

pick_pass : List(U64), List(U64) -> List(U64)
pick_pass = |hand, chosen| {
    if List.len(chosen) == 3 {
        sort_cards(chosen)
    } else {
        rest = List.keep_if(hand, |c| !List.contains(chosen, c))
        best = List.fold(rest, List.first(rest) ?? 0, |acc, c| if pass_danger(c) > pass_danger(acc) { c } else { acc })
        pick_pass(hand, List.append(chosen, best))
    }
}

## How much a card is worth dumping when void in the suit led.
dump_value : U64 -> U64
dump_value = |card| {
    if card == queen_of_spades {
        100
    } else if suit(card) == 3 {
        60 + rank(card)
    } else if card == 38 {
        55
    } else if card == 37 {
        54
    } else {
        rank(card)
    }
}

## The card a CPU seat (or the hint) plays now; always a legal card.
cpu_pick : Model, U64 -> U64
cpu_pick = |model, seat| {
    legal = legal_cards(model, seat)
    match List.first(model.trick) {
        Err(_) => {
            safe = List.keep_if(legal, |c| pass_danger(c) < 54)
            pool = if List.is_empty(safe) { legal } else { safe }
            List.fold(pool, List.first(pool) ?? 0, |acc, c| if pass_danger(c) < pass_danger(acc) { c } else { acc })
        }
        Ok(lead) => {
            following = List.keep_if(legal, |c| suit(c) == suit(lead.card))
            if List.is_empty(following) {
                List.fold(legal, List.first(legal) ?? 0, |acc, c| if dump_value(c) > dump_value(acc) { c } else { acc })
            } else {
                winning = List.fold(model.trick, 0, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > acc { rank(p.card) } else { acc })
                duck = List.keep_if(following, |c| rank(c) < winning)
                if List.is_empty(duck) {
                    List.fold(following, List.first(following) ?? 0, |acc, c| if rank(c) < rank(acc) { c } else { acc })
                } else {
                    List.fold(duck, List.first(duck) ?? 0, |acc, c| if rank(c) > rank(acc) { c } else { acc })
                }
            }
        }
    }
}

## CPU seats pass and play until seat n must act or the match ends, then
## the message says what n does next.
run_cpu : Model, U64 -> Model
run_cpu = |model, fuel| {
    done = cpu_loop(model, fuel)
    if done.phase == "pass" and List.is_empty(list_at(done.passed, 0)) {
        { ..done, last_msg: "${done.last_msg} | your pass: [Hint] [Auto] or pass <3 cards>" }
    } else if done.phase == "play" and done.turn == 0 {
        { ..done, last_msg: "${done.last_msg} | your turn: [Hint] [Auto] or play <card>" }
    } else {
        done
    }
}

cpu_loop : Model, U64 -> Model
cpu_loop = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else if model.phase == "pass" {
        pending = List.find_first([1, 2, 3], |s| List.is_empty(list_at(model.passed, s)))
        match pending {
            Ok(seat) => cpu_loop(apply_pass(model, seat, cpu_pass_cards(model, seat)), fuel - 1)
            Err(_) => model
        }
    } else if model.turn != 0 {
        cpu_loop(apply_play(model, model.turn, cpu_pick(model, model.turn)), fuel - 1)
    } else {
        model
    }
}

# --- Projection ----------------------------------------------------------------

## The lines one viewer may see: only that seat's hand and passes.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    counts = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    scores = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(at(model.scores, s))}+${U64.to_str(at(model.taken, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    last = if List.is_empty(model.last_trick) {
        []
    } else {
        ["last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"]
    }
    low = List.fold(model.scores, at(model.scores, 0), |acc, s| if s < acc { s } else { acc })
    leader = List.find_first(RocList.indices(4), |s| at(model.scores, s) == low) ?? 0
    qs_out = !List.any(model.hands, |h| List.contains(h, queen_of_spades)) and !List.any(model.trick, |p| p.card == queen_of_spades)
    trick_points = List.fold(model.trick, 0, |acc, p| acc + card_points(p.card))
    banner = if model.phase == "over" {
        ["*** MATCH OVER: ${Str.join_with(List.map(model.winners, seat_name), ",")} wins with ${U64.to_str(low)} - [Next] rematch (seed+1) [Reset] replay ***"]
    } else {
        []
    }
    goal = "goal: lowest score wins, match ends at ${U64.to_str(model.target)}; hearts=1 QS=13, all 26 shoots the moon"
    broken_text = if model.broken { "broken" } else { "not broken" }
    qs_text = if qs_out { "gone" } else { "still out" }
    cpu_text = if model.cpu { " (cpu e/s/w, you are n)" } else { "" }
    table = "table: hearts ${broken_text}, QS ${qs_text}, trick points=${U64.to_str(trick_points)}, leader=${seat_name(leader)} (${U64.to_str(low)})"
    buttons = "buttons: [Solo] [Hint] [Auto] [Next] [Reset] [Help]${cpu_text}"
    public = List.concat(List.concat(banner, [goal, "scores (total+hand): ${scores}", "cards held: ${counts}", "trick: ${trick}"]), List.concat(last, [table, buttons]))
    if idx >= 4 {
        public
    } else {
        hand = hand_of(model, idx)
        own = List.map([0, 1, 2, 3], |st| {
            cards = List.keep_if(hand, |c| suit(c) == st)
            "${suit_name(st)}: ${Str.join_with(List.map(cards, rank_name), " ")}"
        })
        mine = list_at(model.passed, idx)
        got = received(model, idx)
        pass_info = if model.phase != "pass" and List.is_empty(got) {
            []
        } else if List.is_empty(mine) {
            ["pass 3 cards ${pass_word(model.hand_no)} to ${seat_name((idx + pass_offset(model.hand_no)) % 4)} - [Hint] suggests, [Auto] passes for you"]
        } else if List.is_empty(got) {
            ["you passed ${deck_text(mine)}, waiting for the others"]
        } else {
            ["you passed ${deck_text(mine)}, received ${deck_text(got)} from ${seat_name((idx + 4 - pass_offset(model.hand_no)) % 4)}"]
        }
        legal = if model.phase == "play" and model.turn == idx { ["your turn, legal: ${Str.join_with(List.map(legal_cards(model, idx), |c| "[${card_name(c)}]"), " ")}"] } else { [] }
        List.concat(List.concat(List.concat(own, pass_info), legal), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = match model.phase {
        "pass" => "pass=${pass_word(model.hand_no)} waiting=${U64.to_str(List.count_if(model.passed, |p| List.is_empty(p)))}"
        "play" => "turn=${seat_name(model.turn)} trick=${U64.to_str(model.tricks + 1)}"
        _ => "winner=${Str.join_with(List.map(model.winners, seat_name), ",")}"
    }
    cpu_tag = if model.cpu { " cpu=on you=n" } else { "" }
    "HEARTS viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} target=${U64.to_str(model.target)}${cpu_tag}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title: "Hearts", app_id: "hearts", viewer: model.viewer, message: model.last_msg, table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: counts, scores, the open trick, the
## commitment and the journal, whose reveals come after the hand ends.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("hearts") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(4), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "hand_points", value: RocJson.Array(List.map(model.taken, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hearts") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(seat_names) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { Str.join_with(List.map(model.winners, seat_name), ",") } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

cards_json : List(List(U64)) -> RocJson
cards_json = |lists| RocJson.Array(List.map(lists, |cards| RocJson.String(deck_text(cards))))

plays_text : List(Play) -> Str
plays_text = |plays| Str.join_with(List.map(plays, |p| "${seat_name(p.seat)}:${card_name(p.card)}"), " ")

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("HEARTS1") },
    { key: "seed", value: num(model.seed) },
    { key: "target", value: num(model.target) },
    { key: "hand_no", value: num(model.hand_no) },
    { key: "hands", value: cards_json(model.hands) },
    { key: "passed", value: cards_json(model.passed) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: num(model.turn) },
    { key: "trick", value: RocJson.String(plays_text(model.trick)) },
    { key: "last_trick", value: RocJson.String(plays_text(model.last_trick)) },
    { key: "last_winner", value: num(model.last_winner) },
    { key: "tricks", value: num(model.tricks) },
    { key: "broken", value: RocJson.Bool(model.broken) },
    { key: "taken", value: RocJson.Array(List.map(model.taken, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "winners", value: RocJson.Array(List.map(model.winners, num)) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment and the original hands are always the dealer's own, and
## then checks that the stored hands and tricks hold every card once.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "HEARTS1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            target = RocJson.get_u64_or(obj, "target", default_target)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            phase = RocJson.get_string_or(obj, "phase", "")
            viewer = RocJson.get_string_or(obj, "viewer", "n")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or target < 1 or target > 1000 or !List.any(["pass", "play", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, target, "n", RocJson.get_bool_or(obj, "cpu", Bool.False)), hand_no: hand_no - 1 })
                hands = List.map(RocJson.get_array_or(obj, "hands", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                passed = List.map(RocJson.get_array_or(obj, "passed", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                trick = parse_plays(RocJson.get_string_or(obj, "trick", ""))
                last_trick = parse_plays(RocJson.get_string_or(obj, "last_trick", ""))
                taken = List.map(RocJson.get_array_or(obj, "taken", []), |v| json_num(v))
                scores = List.map(RocJson.get_array_or(obj, "scores", []), |v| json_num(v))
                winners = List.keep_if(List.map(RocJson.get_array_or(obj, "winners", []), |v| json_num(v)), |s| s < 4)
                tricks = RocJson.get_u64_or(obj, "tricks", 0)
                held = List.fold(hands, List.map(trick, |p| p.card), |acc, h| List.concat(acc, h))
                shape_ok = List.len(hands) == 4 and List.len(passed) == 4 and List.len(taken) == 4 and List.len(scores) == 4 and tricks <= 13
                cards_ok = List.all(held, |c| c < 52) and distinct(held) == List.len(held) and List.len(held) == 52 - tricks * 4
                passes_ok = List.all(passed, |p| List.is_empty(p) or (List.len(p) == 3 and List.all(p, |c| c < 52)))
                if !shape_ok or !cards_ok or !passes_ok {
                    init(0)
                } else {
                    {
                        ..dealt,
                        hands: List.map(hands, sort_cards),
                        passed: passed,
                        phase: phase,
                        turn: RocJson.get_u64_or(obj, "turn", 0) % 4,
                        trick: trick,
                        last_trick: last_trick,
                        last_winner: RocJson.get_u64_or(obj, "last_winner", 0) % 4,
                        tricks: tricks,
                        broken: RocJson.get_bool_or(obj, "broken", Bool.False),
                        taken: taken,
                        scores: scores,
                        winners: winners,
                        viewer: if dealt.cpu { "n" } else if List.any(seat_names, |n| n == viewer) or viewer == "spectator" { viewer } else { "n" },
                        journal: Panel.journal_read(obj, max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY hearts")),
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
        if seat < 4 and card < 52 { List.append(acc, { seat: seat, card: card }) } else { acc }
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

is_point : U64 -> Bool
is_point = |card| suit(card) == 3 or card == queen_of_spades

card_points : U64 -> U64
card_points = |card| if suit(card) == 3 { 1 } else if card == queen_of_spades { 13 } else { 0 }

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

## Each seat passes its three lowest cards.
pass_all : Model -> Model
pass_all = |model| List.fold(RocList.indices(4), model, |m, s| run(m, ["as ${seat_name(s)}", "pass ${deck_text(List.take_first(hand_of(m, s), 3))}"]))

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

expect Sha256.hash_bytes(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect Sha256.hash_bytes([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
expect parse_card("10h") == parse_card("TH") and parse_card("qs") == queen_of_spades and parse_card("1H") == 52 and parse_card("QX") == 52 and parse_card("") == 52

# The deal: every card once, 13 each, sorted, the commitment matches, and
# the same seed gives the same deal.
expect {
    m = init(7)
    all = List.fold(m.hands, [], |acc, h| List.concat(acc, h))
    List.all(m.hands, |h| List.len(h) == 13 and sort_cards(h) == h)
    and distinct(all) == 52
    and m.commit == commitment(1, m.deck)
    and snapshot(init(7)) == snapshot(m)
    and m.phase == "pass"
    and m.last_msg == "DEAL hand 1 pass 3 left"
}

# Projections: a seat sees its own hand and nobody else's; a spectator sees
# none; records carry no card of any hand.
expect {
    m = init(7)
    n_hand = deck_text(hand_of(m, 0))
    e_cards = List.map(hand_of(m, 1), card_name)
    as_n = Str.join_with(projection(m, "n"), "\n")
    as_spec = Str.join_with(projection(m, "spectator"), "\n")
    rec = records(m)
    Str.contains(as_n, "pass 3 cards left to e")
    and !Str.contains(as_spec, "clubs:")
    and Str.contains(as_spec, "cards held: n=13 e=13 s=13 w=13")
    and !Str.contains(rec, n_hand)
    and List.all(hand_of(m, 0), |c| Str.contains(as_n, rank_name(c)))
    and !Str.contains(stdio_view(run(m, ["as spectator"])), "clubs:")
    and List.len(e_cards) == 13
}

# Passing left: each seat's three cards arrive at the next seat, and play
# starts with the holder of the two of clubs.
expect {
    m0 = init(7)
    n_pass = List.take_first(hand_of(m0, 0), 3)
    m1 = pass_all(m0)
    m1.phase == "play"
    and List.all(n_pass, |c| List.contains(hand_of(m1, 1), c))
    and !List.any(n_pass, |c| List.contains(hand_of(m1, 0), c))
    and List.contains(hand_of(m1, m1.turn), two_of_clubs)
    and List.all(m1.hands, |h| List.len(h) == 13)
    and Str.contains(Str.join_with(projection(m1, "e"), "\n"), "received ${deck_text(n_pass)} from n")
}

# Pass errors: a spectator, a card not held, two cards, and a second pass.
expect {
    m0 = init(7)
    not_mine = List.first(hand_of(m0, 1)) ?? 0
    mine = List.take_first(hand_of(m0, 0), 3)
    run(m0, ["as spectator", "pass 2C 3C 4C"]).last_msg == "ERROR: spectator_cannot_act"
    and run(m0, ["pass ${card_name(not_mine)} ${deck_text(List.take_first(mine, 2))}"]).last_msg == "ERROR: not_in_hand"
    and run(m0, ["pass ${deck_text(List.take_first(mine, 2))}"]).last_msg == "ERROR: pass_three_cards"
    and run(m0, ["pass ${deck_text(mine)}", "pass ${deck_text(mine)}"]).last_msg == "ERROR: already_passed"
}

# Play rules: the first lead must be the two of clubs, turns are enforced,
# and a seat that can follow suit must.
expect {
    m1 = pass_all(init(7))
    leader = m1.turn
    other = (leader + 1) % 4
    wrong_lead = List.last(hand_of(m1, leader)) ?? 0
    m2 = run(m1, ["as ${seat_name(leader)}", "play ${card_name(wrong_lead)}"])
    m3 = run(m1, ["as ${seat_name(other)}", "play ${card_name(List.first(hand_of(m1, other)) ?? 0)}"])
    m4 = run(m1, ["as ${seat_name(leader)}", "play 2C"])
    off_suit = List.find_first(hand_of(m4, other), |c| suit(c) != 0) ?? 52
    has_club = List.any(hand_of(m4, other), |c| suit(c) == 0)
    m5 = run(m4, ["as ${seat_name(other)}", "play ${card_name(off_suit)}"])
    m2.last_msg == "ERROR: lead_two_of_clubs"
    and m3.last_msg == "ERROR: not_your_turn ${seat_name(leader)}"
    and m4.last_msg == "PLAYED ${seat_name(leader)} 2C"
    and (!has_club or off_suit == 52 or m5.last_msg == "ERROR: must_follow_suit")
}

# A whole hand: 13 tricks, 26 points scored in all (or a moon), the reveal
# checks the commitment, and hand 2 passes right.
expect {
    m = autoplay(pass_all(init(7)), 52)
    total = List.fold(m.scores, 0, |acc, s| acc + s)
    journal = Str.join_with(m.journal, "\n")
    m.hand_no == 2
    and (total == 26 or total == 78)
    and Str.contains(journal, "hand 1 reveal deck ")
    and Str.contains(journal, "commitment ok")
    and Str.contains(journal, "hand 1 reveal n dealt ")
    and Str.contains(journal, "hand 1 reveal e passed ")
    and Str.contains(m.last_msg, "DEAL hand 2 pass 3 right")
    and List.all(m.hands, |h| List.len(h) == 13)
}

# Hearts cannot be led before one is played, unless the leader holds only
# hearts.
expect {
    base = pass_all(init(7))
    hand = [parse_card("3H"), parse_card("5C")]
    m = { ..base, hands: RocList.replace_at(base.hands, 0, hand), tricks: 3, trick: [], turn: 0, viewer: "n" }
    only_hearts = { ..m, hands: RocList.replace_at(base.hands, 0, [parse_card("3H")]) }
    illegal(m, 0, parse_card("3H")) == "hearts_not_broken"
    and illegal({ ..m, broken: Bool.True }, 0, parse_card("3H")) == ""
    and illegal(only_hearts, 0, parse_card("3H")) == ""
}

# Shooting the moon gives every other seat 26.
expect {
    base = pass_all(init(7))
    m = end_hand({ ..base, taken: [0, 26, 0, 0], tricks: 13, target: 1000 })
    m.scores == [26, 0, 26, 26] and Str.contains(m.last_msg, "e shot the moon")
}

# The match ends at the target and the lowest score wins.
expect {
    base = pass_all(init(7))
    m = end_hand({ ..base, scores: [90, 40, 30, 50], taken: [13, 0, 13, 0], target: 100 })
    m.phase == "over" and m.winners == [1] and Str.contains(m.last_msg, "OVER e won")
}

# Snapshot and restore keep the game mid-trick; a tampered snapshot with a
# duplicated card is refused.
expect {
    m = autoplay(pass_all(init(11)), 6)
    back = restore(snapshot(m))
    bad = snapshot({ ..m, hands: RocList.replace_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    snapshot(back) == snapshot(m)
    and snapshot(restore(bad)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}

# Hand 4 holds: no pass and play starts at once.
expect {
    m = { ..init(3), hand_no: 3 }
    dealt = deal(m)
    dealt.hand_no == 4 and dealt.phase == "play" and Str.contains(dealt.last_msg, "hold, no pass PLAY")
}

# Solo: CPU seats pass at once, and after your [Auto] pass they play
# until it is your turn, with every card still accounted for.
expect {
    m = run(init(7), ["solo"])
    m2 = run(m, ["auto"])
    held = List.fold(m2.hands, List.len(m2.trick), |acc, h| acc + List.len(h))
    m.cpu and m.viewer == "n" and m.phase == "pass"
    and List.is_empty(list_at(m.passed, 0))
    and List.all([1, 2, 3], |s| List.len(list_at(m.passed, s)) == 3)
    and Str.contains(m.last_msg, "your pass")
    and run(m, ["as e"]).viewer == "n"
    and m2.phase == "play" and m2.turn == 0 and held == 52
    and List.len(hand_of(m2, 0)) == 13
}

# Hint changes nothing; a bare card plays it and the CPU seats answer,
# completing the trick and handing the turn back to n.
expect {
    m = run(init(7), ["solo", "auto"])
    hinted = run(m, ["hint"])
    card = cpu_pick(m, 0)
    m2 = run(m, [card_name(card)])
    Str.contains(hinted.last_msg, "HINT play ")
    and hinted.hands == m.hands and List.len(hinted.journal) == List.len(m.journal)
    and m2.turn == 0 and m2.tricks >= 1 and List.len(hand_of(m2, 0)) == 12
    and !List.contains(hand_of(m2, 0), card)
}

# The CPU judgement ducks under the winner when following and dumps the
# queen of spades when void.
expect {
    base = pass_all(init(7))
    ducking = { ..base, hands: RocList.replace_at(base.hands, 0, [parse_card("5C"), parse_card("KC"), queen_of_spades]), trick: [{ seat: 3, card: parse_card("9C") }], tricks: 3, turn: 0 }
    void = { ..ducking, hands: RocList.replace_at(base.hands, 0, [queen_of_spades, parse_card("AH"), parse_card("3D")]) }
    cpu_pick(ducking, 0) == parse_card("5C") and cpu_pick(void, 0) == queen_of_spades
    and List.len(cpu_pass_cards(base, 0)) == 3
}

# Next rematches at seed + 1 keeping target and CPU; reset replays the
# same deal; next is refused before the match ends.
expect {
    over = { ..run(init(7), ["solo", "auto"]), phase: "over", winners: [0], target: 50 }
    nxt = run(over, ["next"])
    again = run(nxt, ["reset"])
    run(init(7), ["next"]).last_msg == "ERROR: game_not_over"
    and nxt.seed == 8 and nxt.target == 50 and nxt.cpu and nxt.phase == "pass"
    and List.all(nxt.scores, |s| s == 0)
    and List.all([1, 2, 3], |s| List.len(list_at(nxt.passed, s)) == 3)
    and again.seed == 8 and again.target == 50 and again.cpu
}

# The view carries the goal, the button row and a match-over banner; a
# solo snapshot round-trips with the CPU flag (older snapshots have no
# cpu field and restore with it off, via get_bool_or's default).
expect {
    m = run(init(7), ["solo", "auto"])
    over = { ..m, phase: "over", winners: [0] }
    Str.contains(stdio_view(init(7)), "[Solo]")
    and Str.contains(stdio_view(init(7)), "[Auto]")
    and Str.contains(stdio_view(init(7)), "goal: lowest score wins")
    and Str.contains(stdio_view(over), "MATCH OVER")
    and Str.contains(stdio_view(over), "[Next]")
    and restore(snapshot(m)).cpu
    and snapshot(restore(snapshot(m))) == snapshot(m)
}
