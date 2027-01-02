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
##   from their own hand and the public table only, and sharpening as the
##   hand number and target pressure rise (the view's heat line). `hint`
##   suggests a pass or a play for +1 assist debt, `auto` makes that move
##   for +2, at most 4 assists per seat per hand, and the debt is added
##   to that seat's score when the hand ends, so neither is a free
##   oracle. A bare card (`QS`) plays it, `next` rematches at seed + 1
##   once the match is over and `reset` replays the same deal; both keep
##   the target and the CPU setting. Commands are case-insensitive, junk
##   is refused loudly with no game-state change, and the view declares a
##   state-aware `Buttons: [cmd] ...` row whose every label is a command
##   the parser accepts verbatim in that state.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand and the cards it passed and received; a
##   spectator sees no hand. Other hands appear only as card counts, and
##   records carry no hidden card.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck, every original hand and every pass, and
##   checks the deck against the commitment.

Play : { seat : U64, card : U64 }

Model : {
    difficulty : Str,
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
    debt : List(U64),
    assists : List(U64),
    assist_total : List(U64),
    quit : Bool,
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

max_assists : U64
max_assists = 4

hint_cost : U64
hint_cost = 1

auto_cost : U64
auto_cost = 2

## Every seed lands in 1..1000000006, so a seed that is a multiple of
## the old modulus can no longer collapse to the ignored seed 0.
normalize_seed : U64 -> U64
normalize_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % 1000000006 + 1 }

init : U64 -> Model
init = |seed| new_match(normalize_seed(seed), default_target, "n", Bool.False)

new_match : U64, U64, Str, Bool -> Model
new_match = |seed, target, viewer, cpu| {
    blank = {
        difficulty: "normal",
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
        debt: [0, 0, 0, 0],
        assists: [0, 0, 0, 0],
        assist_total: [0, 0, 0, 0],
        quit: Bool.False,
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
commitment = |hand_no, cards| Blake3.hash_bytes(Str.to_utf8("hearts hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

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
        phase: "pass",
        turn: 0,
        trick: [],
        last_trick: [],
        last_winner: 0,
        tricks: 0,
        broken: Bool.False,
        taken: [0, 0, 0, 0],
        winners: [],
        debt: [0, 0, 0, 0],
        assists: [0, 0, 0, 0],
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

## Commands and arguments are canonicalised to lower case, so a button
## label sent verbatim, a shouted command and a typed command all parse
## the same way. A bare card wins over a same-spelled command: `AS` is
## the ace of spades, not the viewer command with its argument missing.
## Junk (empty, unknown, wrong argument count, illegal move) is refused
## loudly and changes nothing but the message: no step is counted and
## the CPU seats do not move.
id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    parsed = Line.parse_line(raw)
    command = lower(parsed.command)
    args = List.map(parsed.args, lower)
    bare_card = parse_card(command) < 52 and List.is_empty(args)
    acted = bare_card or List.any(["pass", "play", "solo", "cpu", "auto", "next", "reset", "rematch", "restart", "new"], |c| c == command)
    known = bare_card or List.any(["as", "pass", "play", "new", "solo", "cpu", "hint", "auto", "next", "reset", "rematch", "restart", "help", "quit"], |c| c == command)
    arity_ok = match command {
        "as" => bare_card or List.len(args) == 1
        "play" => List.len(args) == 1
        "new" => List.len(args) == 1 or List.len(args) == 2
        "cpu" => List.len(args) == 1
        "pass" => Bool.True
        _ => List.is_empty(args)
    }
    quit_blocked = model.quit and !List.any(["reset", "rematch", "restart", "new", "help"], |c| c == command)
    moved = if command == "" {
        { ..model, last_msg: "ERROR: empty_command (try help; the Buttons row lists exact commands)" }
    } else if quit_blocked {
        { ..model, last_msg: "ERROR: quit_already (reset or new to play again)" }
    } else if !known {
        { ..model, last_msg: "ERROR: unknown_command ${echo_safe(command)} (try help)" }
    } else if !arity_ok {
        { ..model, last_msg: "ERROR: usage ${usage_for(command)}" }
    } else {
        match command {
            "as" => if bare_card { handle_play(model, command) } else { handle_as(model, arg(args, 0)) }
            "pass" => handle_pass(model, args)
            "play" => handle_play(model, arg(args, 0))
            "new" => handle_new(model, args)
            "solo" => handle_cpu(model, "on")
            "cpu" => handle_cpu(model, arg(args, 0))
            "hint" => handle_hint(model)
            "auto" => handle_auto(model)
            "next" => handle_next(model)
            "reset" => handle_reset(model)
            "rematch" => handle_reset(model)
            "restart" => handle_reset(model)
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, quit: Bool.True, last_msg: "BYE hearts (reset or new to play again)" }
            _ => handle_play(model, command)
        }
    }
    refused = Str.contains(moved.last_msg, "ERROR:")
    # CPU opponents answer inside the same update, until it is seat n
    # again (its pass or its play) or the match is over.
    next = if moved.cpu and acted and !refused { run_cpu(moved, 400) } else { moved }
    if refused or (command == "as" and !bare_card) or command == "help" { next } else { { ..next, steps: next.steps + 1 } }
}

lower : Str -> Str
lower = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## A refused command echoed back with brackets and other punctuation
## flattened, so junk can never pose as a button label.
echo_safe : Str -> Str
echo_safe = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 95 or b == 45 { b } else { 63 }))

usage_for : Str -> Str
usage_for = |command| match command {
    "as" => "as n|e|s|w|spectator"
    "play" => "play <card>"
    "new" => "new <seed> [target]"
    "cpu" => "cpu on|off"
    _ => "${command} takes no arguments"
}

help_text : Str
help_text = "COMMANDS: solo (cpu e/s/w, you are n) | cpu off | hint (+1 debt) | auto (+2 debt, cap 4 assists/hand, debt scores at hand end) | pass <card> <card> <card> | play <card> or just <card> | as n|e|s|w|spectator | next (after match over) | reset | new <seed> [target] | quit | help. The Buttons row lists the exact commands valid now. Lowest score wins; hearts=1, QS=13. Cards: 2C, 10D or TD, QS, AH"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if model.cpu and who != "n" {
        { ..model, last_msg: "ERROR: cpu_mode_you_are_n (cpu off for hotseat)" }
    } else if List.any(seat_names, |n| n == who) or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer (as n|e|s|w|spectator)" }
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
        fresh = new_match(normalize_seed(seed), target, if model.cpu { "n" } else { model.viewer }, model.cpu)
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

## Charge one assist: debt points that score against the seat when the
## hand ends, capped per seat per hand.
charge_assist : Model, U64, U64 -> Model
charge_assist = |model, seat, cost| {
    ..model,
    debt: RocList.replace_at(model.debt, seat, at(model.debt, seat) + cost),
    assists: RocList.replace_at(model.assists, seat, at(model.assists, seat) + 1),
    assist_total: RocList.replace_at(model.assist_total, seat, at(model.assist_total, seat) + 1),
}

assist_note : Model, U64, U64 -> Str
assist_note = |model, seat, cost| "cost +${U64.to_str(cost)} debt (debt=${U64.to_str(at(model.debt, seat))}, assists ${U64.to_str(at(model.assists, seat))}/${U64.to_str(max_assists)} this hand)"

## A suggested move for the viewing seat, from its own hand and the
## public trick only (the same judgement the CPU seats use), charged
## as assist debt and refused once the hand's assist cap is spent.
handle_hint : Model -> Model
handle_hint = |model| {
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) =>
            if model.phase == "over" {
                { ..model, last_msg: "ERROR: match_over_use_next" }
            } else if model.phase == "pass" and !List.is_empty(list_at(model.passed, seat)) {
                { ..model, last_msg: "ERROR: already_passed" }
            } else if model.phase == "play" and seat != model.turn {
                { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
            } else if at(model.assists, seat) >= max_assists {
                { ..model, last_msg: "ERROR: assist_cap_reached (${U64.to_str(max_assists)}/hand; play it yourself)" }
            } else {
                charged = charge_assist(model, seat, hint_cost)
                auto_hint = if at(charged.assists, seat) < max_assists { " or [auto]" } else { " (assist cap now reached)" }
                if model.phase == "pass" {
                    { ..charged, last_msg: "HINT pass ${deck_text(cpu_pass_cards(model, seat))} (shed the danger cards), ${assist_note(charged, seat, hint_cost)}${auto_hint}" }
                } else {
                    card = cpu_pick(model, seat)
                    reason = match List.first(model.trick) {
                        Err(_) => "lead low and safe"
                        Ok(lead) => if suit(card) != suit(lead.card) { "you are void: dump a danger card" } else { "follow suit, ducking under the winner if you can" }
                    }
                    { ..charged, last_msg: "HINT play ${card_name(card)} (${reason}), ${assist_note(charged, seat, hint_cost)}${auto_hint}" }
                }
            }
    }
}

## Make the suggested move for the viewing seat, at double the hint's
## debt and under the same per-hand cap.
handle_auto : Model -> Model
handle_auto = |model| {
    match acting_seat(model) {
        Err(_) => { ..model, last_msg: "ERROR: spectator_cannot_act" }
        Ok(seat) =>
            if model.phase == "over" {
                { ..model, last_msg: "ERROR: match_over_use_next" }
            } else if model.phase == "pass" and !List.is_empty(list_at(model.passed, seat)) {
                { ..model, last_msg: "ERROR: already_passed" }
            } else if model.phase == "play" and seat != model.turn {
                { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
            } else if at(model.assists, seat) >= max_assists {
                { ..model, last_msg: "ERROR: assist_cap_reached (${U64.to_str(max_assists)}/hand; play it yourself)" }
            } else {
                charged = charge_assist(model, seat, auto_cost)
                moved = if model.phase == "pass" {
                    apply_pass(charged, seat, cpu_pass_cards(model, seat))
                } else {
                    apply_play(charged, seat, cpu_pick(model, seat))
                }
                { ..moved, last_msg: "AUTO ${moved.last_msg} (${assist_note(charged, seat, auto_cost)})" }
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
            } else if List.len(cards) != 3 {
                { ..model, last_msg: "ERROR: pass_three_cards" }
            } else if List.any(cards, |c| c >= 52) {
                { ..model, last_msg: "ERROR: invalid_card (cards look like QS, 10D, AH)" }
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
    base_adds = match moon {
        Ok(shooter) => List.map(RocList.indices(4), |s| if s == shooter { 0 } else { 26 })
        Err(_) => model.taken
    }
    # Assist debt scores on top of the hand, moon or no moon.
    adds = List.map(RocList.indices(4), |s| at(base_adds, s) + at(model.debt, s))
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
        { ..over, last_msg: "OVER ${names} won ${score_text} commitment ${check}${moon_note} ${grade_line(over)} [next] rematch [reset] replay" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}${moon_note}. ${next.last_msg}" }
    }
}

# --- CPU opponents -------------------------------------------------------------
#
# Fair play: a CPU seat decides from its own hand and the public trick,
# scores and broken flag only, never another seat's cards. It sheds the
# queen of spades, the ace and king of spades and high hearts in the
# pass; leads low; ducks under the current winner when following, sheds
# its highest card of the suit when forced to win it, and dumps the
# queen, then high hearts, when void in the suit led. Heat rises with
# the hand number and again when a seat is within a hand of the target:
# at heat 3+ the pass also hunts voids and the lead flushes spades when
# the queen is not in its own hand.

## Escalating challenge: 1 on hand 1, +1 per hand to 5, +1 more when
## any seat is within 26 of the target, capped at 6.
heat : Model -> U64
heat = |model| {
    base = if model.hand_no > 5 { 5 } else { model.hand_no }
    top = List.fold(model.scores, 0, |acc, s| if s > acc { s } else { acc })
    pressured = base + (if top + 26 >= model.target { 1 } else { 0 })
    if pressured > 6 { 6 } else { pressured }
}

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

## Pass danger in context: at heat 3+ a short suit is worth shedding
## to manufacture a void to dump danger into later.
pass_danger_in : List(U64), U64, U64 -> U64
pass_danger_in = |hand, card, heat_level| {
    suit_count = List.count_if(hand, |c| suit(c) == suit(card))
    void_bonus = if heat_level >= 3 and suit_count == 1 { 30 } else if heat_level >= 3 and suit_count == 2 { 12 } else { 0 }
    pass_danger(card) + void_bonus
}

## The three cards a CPU seat (or the hint) passes.
cpu_pass_cards : Model, U64 -> List(U64)
cpu_pass_cards = |model, seat| pick_pass(hand_of(model, seat), [], heat(model))

pick_pass : List(U64), List(U64), U64 -> List(U64)
pick_pass = |hand, chosen, heat_level| {
    if List.len(chosen) == 3 {
        sort_cards(chosen)
    } else {
        rest = List.keep_if(hand, |c| !List.contains(chosen, c))
        best = List.fold(rest, List.first(rest) ?? 0, |acc, c| if pass_danger_in(hand, c, heat_level) > pass_danger_in(hand, acc, heat_level) { c } else { acc })
        pick_pass(hand, List.append(chosen, best), heat_level)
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
            # Heat 3+: flush the queen out with a low spade when it is
            # not in this seat's own hand.
            flush = List.keep_if(legal, |c| suit(c) == 2 and rank(c) < rank(queen_of_spades))
            if heat(model) >= 3 and !List.contains(hand_of(model, seat), queen_of_spades) and !List.is_empty(flush) {
                List.fold(flush, List.first(flush) ?? 0, |acc, c| if rank(c) < rank(acc) { c } else { acc })
            } else {
                safe = List.keep_if(legal, |c| pass_danger(c) < 54)
                pool = if List.is_empty(safe) { legal } else { safe }
                List.fold(pool, List.first(pool) ?? 0, |acc, c| if pass_danger(c) < pass_danger(acc) { c } else { acc })
            }
        }
        Ok(lead) => {
            following = List.keep_if(legal, |c| suit(c) == suit(lead.card))
            if List.is_empty(following) {
                List.fold(legal, List.first(legal) ?? 0, |acc, c| if dump_value(c) > dump_value(acc) { c } else { acc })
            } else {
                winning = List.fold(model.trick, 0, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > acc { rank(p.card) } else { acc })
                duck = List.keep_if(following, |c| rank(c) < winning)
                if List.is_empty(duck) and suit(lead.card) != 2 {
                    # Forced to win the trick anyway: shed the highest
                    # card of the suit instead of keeping it to win a
                    # later, pointier trick. Spades keep the low card,
                    # so the ace/king are never dumped under the queen.
                    List.fold(following, List.first(following) ?? 0, |acc, c| if rank(c) > rank(acc) { c } else { acc })
                } else if List.is_empty(duck) {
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
    assist = if at(done.assists, 0) < max_assists { "[hint] [auto] or " } else { "" }
    capped = if at(done.assists, 0) < max_assists { "" } else { " (assist cap reached)" }
    if done.phase == "pass" and List.is_empty(list_at(done.passed, 0)) and !Str.contains(done.last_msg, "your pass") {
        { ..done, last_msg: "${done.last_msg} | your pass: ${assist}pass <3 cards>${capped}" }
    } else if done.phase == "play" and done.turn == 0 and !Str.contains(done.last_msg, "your turn") {
        { ..done, last_msg: "${done.last_msg} | your turn: ${assist}play <card>${capped}" }
    } else {
        done
    }
}

## Whether a CPU seat still owes a pass or a play (only possible in a
## restored snapshot; live updates always run the CPU seats out).
cpu_pending : Model -> Bool
cpu_pending = |model| model.cpu and ((model.phase == "pass" and List.any([1, 2, 3], |s| List.is_empty(list_at(model.passed, s)))) or (model.phase == "play" and model.turn != 0))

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

## The grade for the viewing seat (the leader, for a spectator):
## provisional while the match runs, final once it is over. Winning
## big with few assists grades S; trailing far grades D.
grade_line : Model -> Str
grade_line = |model| {
    idx = seat_index(model.viewer)
    low = List.fold(model.scores, at(model.scores, 0), |acc, s| if s < acc { s } else { acc })
    leader = List.find_first(RocList.indices(4), |s| at(model.scores, s) == low) ?? 0
    seat = if idx < 4 { idx } else { leader }
    own = at(model.scores, seat)
    behind = own - low
    others_low = List.fold(List.keep_if(RocList.indices(4), |s| s != seat), 1000000, |acc, s| if at(model.scores, s) < acc { at(model.scores, s) } else { acc })
    ahead = if own <= others_low { others_low - own } else { 0 }
    assists = at(model.assist_total, seat)
    won = model.phase == "over" and List.contains(model.winners, seat)
    letter = if won {
        if assists == 0 and ahead >= 20 { "S" } else if assists <= 4 and ahead >= 10 { "A" } else if ahead > 0 { "B" } else { "C" }
    } else if behind == 0 {
        "A"
    } else if behind <= 10 {
        "B"
    } else if behind <= 25 {
        "C"
    } else {
        "D"
    }
    if model.phase == "over" {
        margin = if won { ahead } else { behind }
        outcome = if won { "won" } else { "lost" }
        "GRADE: ${letter} for ${seat_name(seat)} (${outcome} by ${U64.to_str(margin)}, assists ${U64.to_str(assists)})"
    } else {
        "GRADE: provisional ${letter} for ${seat_name(seat)} (${U64.to_str(behind)} behind leader, assists ${U64.to_str(assists)}; hint +1 debt, auto +2, cap ${U64.to_str(max_assists)}/hand)"
    }
}

## The verbatim button row for this state: every bracket label is a
## command the parser accepts exactly as written right now (legal
## cards on your turn, hint/auto only while an assist is available
## and it is your move, next only once the match is over).
buttons_line : Model -> Str
buttons_line = |model| {
    idx = seat_index(model.viewer)
    can_assist = idx < 4 and at(model.assists, idx) < max_assists and ((model.phase == "pass" and List.is_empty(list_at(model.passed, idx))) or (model.phase == "play" and model.turn == idx))
    cards = if model.phase == "play" and idx < 4 and model.turn == idx and !model.quit {
        List.map(legal_cards(model, idx), card_name)
    } else {
        []
    }
    labels = if model.quit {
        ["reset", "help"]
    } else if model.phase == "over" {
        ["next", "reset", "help"]
    } else {
        List.concat(
            List.concat(cards, if can_assist { ["hint", "auto"] } else { [] }),
            List.concat(if model.cpu { ["cpu off"] } else { ["solo"] }, ["reset", "help"]),
        )
    }
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"
}

## The lines one viewer may see: only that seat's hand and passes.
## Everything else is public table state: scores, counts, the open
## trick, whether hearts are broken and whether the queen has been
## played yet (both knowable from the tricks everyone watched).
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    projected = if List.len(model.hands) == 4 { HiddenView.own_only(idx, model.hands) } else { HiddenView.concealed(model.hands) }
    row = |s| List.get(projected, s) ?? Redacted(0)
    counts = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(HiddenView.hand_len(row(s)))}"), " ")
    scores = Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(at(model.scores, s))}+${U64.to_str(at(model.taken, s))}+${U64.to_str(at(model.debt, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    # The last trick rides on the trick line: the table view keeps
    # fourteen projection lines, and a fifteenth (own hand, pass info,
    # banner or legal line, the public lines and a separate last-trick
    # line) pushes the buttons row off the end in play and over states.
    last = if List.is_empty(model.last_trick) {
        ""
    } else {
        "; last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"
    }
    low = List.fold(model.scores, at(model.scores, 0), |acc, s| if s < acc { s } else { acc })
    leader = List.find_first(RocList.indices(4), |s| at(model.scores, s) == low) ?? 0
    top = List.fold(model.scores, 0, |acc, s| if s > acc { s } else { acc })
    closest = List.find_first(RocList.indices(4), |s| at(model.scores, s) == top) ?? 0
    qs_in_trick = List.any(model.trick, |p| p.card == queen_of_spades)
    qs_gone = !qs_in_trick and !List.any(model.hands, |h| List.contains(h, queen_of_spades))
    trick_points = List.fold(model.trick, 0, |acc, p| acc + card_points(p.card))
    trick_winner_text = match List.first(model.trick) {
        Err(_) => ""
        Ok(lead) => {
            best = List.fold(model.trick, lead, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > rank(acc.card) { p } else { acc })
            ", ${seat_name(best.seat)} winning it"
        }
    }
    banner = if model.quit {
        ["*** QUIT: reset or new to play again ***"]
    } else if model.phase == "over" {
        ["*** MATCH OVER: ${Str.join_with(List.map(model.winners, seat_name), ",")} wins with ${U64.to_str(low)} - [next] rematch (seed+1) [reset] replay ***"]
    } else {
        []
    }
    goal = "GOAL: lowest score wins, match ends when a seat reaches ${U64.to_str(model.target)}; hearts=1 QS=13, all 26 shoots the moon"
    broken_text = if model.broken { "broken" } else { "not broken" }
    qs_text = if qs_in_trick { "in this trick" } else if qs_gone { "gone" } else { "still out" }
    cpu_text = if model.cpu { " (cpu e/s/w, you are n)" } else { "" }
    danger = "DANGER: QS ${qs_text}, hearts ${broken_text}, trick worth ${U64.to_str(trick_points)}${trick_winner_text}, ${seat_name(closest)} closest to target at ${U64.to_str(top)}/${U64.to_str(model.target)}, leader ${seat_name(leader)} (${U64.to_str(low)}), heat ${U64.to_str(heat(model))}${cpu_text}"
    table = "table: hand ${U64.to_str(model.hand_no)}, assist debt ${Str.join_with(List.map(RocList.indices(4), |s| "${seat_name(s)}=${U64.to_str(at(model.debt, s))}"), " ")}"
    public = List.concat(banner, [goal, danger, grade_line({ ..model, viewer: viewer }), "scores (total+hand+debt): ${scores}", "cards held: ${counts}", "trick: ${trick}${last}", table, buttons_line({ ..model, viewer: viewer })])
    if idx >= 4 or !HiddenView.is_visible(row(idx)) {
        public
    } else {
        hand = HiddenView.visible_cards(row(idx))
        own = List.map([0, 1, 2, 3], |st| {
            cards = List.keep_if(hand, |c| suit(c) == st)
            "${suit_name(st)}: ${Str.join_with(List.map(cards, rank_name), " ")}"
        })
        mine = list_at(model.passed, idx)
        got = received(model, idx)
        # Once over, the pass recap is dropped: with the banner it
        # would make fourteen projection lines and put the buttons
        # row last, where a line-capped table view can push it off.
        pass_info = if model.quit or model.phase == "over" or (model.phase != "pass" and List.is_empty(got)) {
            []
        } else if List.is_empty(mine) {
            if at(model.assists, idx) < max_assists {
                ["pass 3 cards ${pass_word(model.hand_no)} to ${seat_name((idx + pass_offset(model.hand_no)) % 4)} - [hint] suggests (+1 debt), [auto] passes for you (+2 debt)"]
            } else {
                ["pass 3 cards ${pass_word(model.hand_no)} to ${seat_name((idx + pass_offset(model.hand_no)) % 4)} - assist cap reached, pass them yourself"]
            }
        } else if List.is_empty(got) {
            ["you passed ${deck_text(mine)}, waiting for the others"]
        } else {
            ["you passed ${deck_text(mine)}, received ${deck_text(got)} from ${seat_name((idx + 4 - pass_offset(model.hand_no)) % 4)}"]
        }
        legal = if model.phase == "play" and model.turn == idx and !model.quit { ["your turn, legal: ${Str.join_with(List.map(legal_cards(model, idx), |c| "[${card_name(c)}]"), " ")}"] } else { [] }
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
    "HEARTS viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} target=${U64.to_str(model.target)} heat=${U64.to_str(heat(model))}${cpu_tag}"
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
    { key: "assist_debt", value: RocJson.Array(List.map(model.debt, num)) },
    { key: "assists", value: RocJson.Array(List.map(model.assist_total, num)) },
    { key: "heat", value: num(heat(model)) },
    { key: "grade", value: RocJson.String(grade_line(model)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    # A hint names cards from the viewer's own hand; records are public.
    { key: "last_msg", value: RocJson.String(if Str.contains(model.last_msg, "HINT ") { "HINT (private)" } else { model.last_msg }) },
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
    # Additive suffix: older snapshots have none of these keys and
    # restore with zero debt/assists and quit off.
    { key: "debt", value: RocJson.Array(List.map(model.debt, num)) },
    { key: "assists", value: RocJson.Array(List.map(model.assists, num)) },
    { key: "assist_total", value: RocJson.Array(List.map(model.assist_total, num)) },
    { key: "quit", value: RocJson.Bool(model.quit) },
]), "{}")

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment and the original hands are always the dealer's own, and
## then bounds every stored field against what a real game can reach:
## cards held once with honest hand sizes, taken points equal to the
## completed tricks' points, scores and winners consistent with the
## target, passes out of the dealt hand, consecutive trick seats with
## the turn to match, an honest last trick and broken flag, assist
## debt within its cap, and no journal reveal of the live hand. Newer
## fields ride as an additive suffix, so older snapshots restore with
## zero debt/assists and quit off.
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
                hands = List.map(List.map(RocJson.get_array_or(obj, "hands", []), |v| parse_cards(RocJson.as_string_or(v, ""))), sort_cards)
                passed = List.map(RocJson.get_array_or(obj, "passed", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                trick = parse_plays(RocJson.get_string_or(obj, "trick", ""))
                last_trick = parse_plays(RocJson.get_string_or(obj, "last_trick", ""))
                taken = List.map(RocJson.get_array_or(obj, "taken", []), |v| json_num(v))
                scores = List.map(RocJson.get_array_or(obj, "scores", []), |v| json_num(v))
                winners = List.map(RocJson.get_array_or(obj, "winners", []), |v| json_num(v))
                tricks = RocJson.get_u64_or(obj, "tricks", 0)
                turn = RocJson.get_u64_or(obj, "turn", 0)
                last_winner = RocJson.get_u64_or(obj, "last_winner", 0)
                broken = RocJson.get_bool_or(obj, "broken", Bool.False)
                journal = Panel.journal_read(obj, max_journal)
                steps = RocJson.get_u64_or(obj, "steps", 0)
                last_msg = Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY hearts"))
                # Additive suffix fields: absent in older snapshots, which
                # restore with zero debt/assists and quit off.
                debt = numbers_or_zeros(obj, "debt")
                assists = numbers_or_zeros(obj, "assists")
                assist_total = numbers_or_zeros(obj, "assist_total")
                held = List.fold(hands, List.map(trick, |p| p.card), |acc, h| List.concat(acc, h))
                completed_cards = List.keep_if(RocList.indices(52), |c| !List.contains(held, c))
                offset = pass_offset(hand_no)
                low = List.fold(scores, 1000000, |acc, x| if x < acc { x } else { acc })
                top = List.fold(scores, 0, |acc, x| if x > acc { x } else { acc })
                completed_hands = if phase == "over" { hand_no } else { hand_no - 1 }
                shape_ok = List.len(hands) == 4 and List.len(passed) == 4 and List.len(taken) == 4 and List.len(scores) == 4 and List.len(debt) == 4 and List.len(assists) == 4 and List.len(assist_total) == 4 and tricks <= 13 and turn < 4 and last_winner < 4 and steps <= 10000000 and List.len(Str.to_utf8(last_msg)) <= 600
                cards_ok = List.all(held, |c| c < 52) and distinct(held) == List.len(held) and List.len(held) == 52 - tricks * 4
                # Points taken are exactly the points of the completed
                # tricks' cards; no seat can hold more than a whole hand.
                taken_sum : U64
                taken_sum = List.fold(taken, 0, |acc, t| acc + t)
                taken_ok = List.all(taken, |t| t <= 26) and taken_sum == List.fold(completed_cards, 0, |acc, c| acc + card_points(c))
                # A running match has nobody at the target yet; a finished
                # one has somebody there and exactly the lowest scorers as
                # winners. No score outruns 26 points plus max debt a hand.
                scores_ok = List.all(scores, |x| x <= target + 34 and x <= 34 * completed_hands) and (if phase == "over" {
                    top >= target and winners == List.keep_if(RocList.indices(4), |seat| at(scores, seat) == low)
                } else {
                    List.is_empty(winners) and top < target
                })
                assists_ok = List.all(RocList.indices(4), |seat| at(assists, seat) <= max_assists and at(debt, seat) >= at(assists, seat) and at(debt, seat) <= 2 * at(assists, seat) and at(assist_total, seat) >= at(assists, seat) and at(assist_total, seat) <= max_assists * hand_no)
                # Passes come out of the dealt hand; once exchanged they
                # are gone from the passer's hand and all twelve differ.
                passes_ok = if offset == 0 {
                    List.all(passed, |p| List.is_empty(p))
                } else if phase == "pass" {
                    List.all(RocList.indices(4), |seat| List.is_empty(list_at(passed, seat)) or (List.len(list_at(passed, seat)) == 3 and distinct(list_at(passed, seat)) == 3 and List.all(list_at(passed, seat), |c| List.contains(list_at(dealt.dealt, seat), c))))
                    and !List.all(passed, |p| List.len(p) == 3)
                } else {
                    List.all(RocList.indices(4), |seat| List.len(list_at(passed, seat)) == 3 and List.all(list_at(passed, seat), |c| List.contains(list_at(dealt.dealt, seat), c) and !List.contains(list_at(hands, seat), c)))
                    and distinct(List.fold(passed, [], |acc, p| List.concat(acc, p))) == 12
                }
                trick_ok = List.len(trick) <= 3 and plays_consecutive(trick) and (List.is_empty(trick) or turn == ((List.first(trick) ?? { seat: 0, card: 0 }).seat + List.len(trick)) % 4) and (tricks != 0 or List.is_empty(trick) or (List.first(trick) ?? { seat: 0, card: 0 }).card == two_of_clubs)
                sizes_ok = if phase == "pass" {
                    offset != 0 and tricks == 0 and List.is_empty(trick) and hands == dealt.dealt
                } else if phase == "play" {
                    tricks <= 12 and List.all(RocList.indices(4), |seat| List.len(list_at(hands, seat)) == 13 - tricks - (if List.any(trick, |p| p.seat == seat) { 1 } else { 0 })) and (tricks != 0 or !List.is_empty(trick) or List.contains(list_at(hands, turn), two_of_clubs))
                } else {
                    tricks == 13 and List.is_empty(trick) and List.all(hands, |h| List.is_empty(h))
                }
                # Older snapshots kept the previous hand's last trick into
                # the next deal, so at tricks == 0 it may be that stale
                # trick; once tricks are played it must be the real one:
                # completed cards, consecutive seats, honest winner.
                last_ok = if tricks == 0 {
                    List.is_empty(last_trick) or (List.len(last_trick) == 4 and plays_consecutive(last_trick) and distinct(List.map(last_trick, |p| p.card)) == 4)
                } else {
                    List.len(last_trick) == 4 and plays_consecutive(last_trick) and List.all(last_trick, |p| List.contains(completed_cards, p.card)) and trick_winner(last_trick) == last_winner
                }
                broken_ok = broken == (List.any(completed_cards, |c| suit(c) == 3) or List.any(trick, |p| suit(p.card) == 3))
                # The journal may not reveal the hand still being played,
                # nor claim a match over that has not happened.
                journal_ok = List.all(journal, |line| List.len(Str.to_utf8(line)) <= 300 and (phase == "over" or (!Str.contains(line, "hand ${U64.to_str(hand_no)} reveal") and !Str.contains(line, "match over"))))
                if !shape_ok or !cards_ok or !taken_ok or !scores_ok or !assists_ok or !passes_ok or !trick_ok or !sizes_ok or !last_ok or !broken_ok or !journal_ok {
                    init(0)
                } else {
                    restored = {
                        ..dealt,
                        hands: hands,
                        passed: passed,
                        phase: phase,
                        turn: turn,
                        trick: trick,
                        last_trick: last_trick,
                        last_winner: last_winner,
                        tricks: tricks,
                        broken: broken,
                        taken: taken,
                        scores: scores,
                        winners: winners,
                        viewer: if dealt.cpu { "n" } else if List.any(seat_names, |n| n == viewer) or viewer == "spectator" { viewer } else { "n" },
                        debt: debt,
                        assists: assists,
                        assist_total: assist_total,
                        quit: RocJson.get_bool_or(obj, "quit", Bool.False),
                        journal: journal,
                        steps: steps,
                        last_msg: last_msg,
                    }
                    if cpu_pending(restored) and !restored.quit { run_cpu(restored, 400) } else { restored }
                }
            }
        }
}

## An additive-suffix number list, or zeros when an older snapshot
## does not carry the key at all.
numbers_or_zeros : RocJson, Str -> List(U64)
numbers_or_zeros = |obj, key| {
    values = RocJson.get_array_or(obj, key, [])
    if List.is_empty(values) { [0, 0, 0, 0] } else { List.map(values, json_num) }
}

plays_consecutive : List(Play) -> Bool
plays_consecutive = |plays| match List.first(plays) {
    Err(_) => Bool.True
    Ok(first) => List.all(RocList.indices(List.len(plays)), |i| (List.get(plays, i) ?? first).seat == (first.seat + i) % 4)
}

trick_winner : List(Play) -> U64
trick_winner = |plays| {
    lead = List.first(plays) ?? { seat: 0, card: 0 }
    (List.fold(plays, lead, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > rank(acc.card) { p } else { acc })).seat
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

## Play a solo match out as seat n, sending only typed commands (a
## pass line, then bare card labels exactly as the Buttons row shows).
finish_solo : Model, U64 -> Model
finish_solo = |model, fuel| {
    if fuel == 0 or model.phase == "over" {
        model
    } else if model.phase == "pass" {
        finish_solo(run(model, ["pass ${deck_text(cpu_pass_cards(model, 0))}"]), fuel - 1)
    } else {
        finish_solo(run(model, [card_name(cpu_pick(model, 0))]), fuel - 1)
    }
}

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_bytes([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"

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

# Solo: CPU seats pass at once, and after your auto pass they play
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
    Str.contains(stdio_view(init(7)), "[solo]")
    and Str.contains(stdio_view(init(7)), "[auto]")
    and Str.contains(stdio_view(init(7)), "GOAL: lowest score wins")
    and Str.contains(stdio_view(over), "MATCH OVER")
    and Str.contains(stdio_view(over), "[next]")
    and restore(snapshot(m)).cpu
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Buttons are state-aware and verbatim: the pass row offers hint/auto/
# solo but no next, a spectator gets no move buttons, the play row
# offers exactly the legal cards, and sending a label as written (any
# case) is accepted in that state, the ace of spades included: a bare
# AS is a card, not the viewer command missing its argument.
expect {
    m = init(7)
    pass_view = stdio_view(m)
    spec_view = stdio_view(run(m, ["as spectator"]))
    solo = run(m, ["SoLo"])
    play = run(solo, ["AUTO"])
    card = cpu_pick(play, 0)
    played = run(play, [card_name(card)])
    ace = run({ ..play, hands: RocList.replace_at(play.hands, 0, [parse_card("AS"), parse_card("3C")]), trick: [], tricks: 3, turn: 0 }, ["AS"])
    Str.contains(pass_view, "Buttons: [hint] [auto] [solo] [reset] [help]")
    and Str.contains(spec_view, "Buttons: [solo] [reset] [help]")
    and !Str.contains(pass_view, "[next]")
    and solo.cpu and play.phase == "play" and play.turn == 0
    and Str.contains(stdio_view(play), "Buttons: [")
    and Str.contains(stdio_view(play), "[${card_name(card)}]")
    and Str.contains(stdio_view(play), "[cpu off] [reset] [help]")
    and List.len(hand_of(played, 0)) == 12
    and !List.contains(hand_of(ace, 0), parse_card("AS"))
    and Str.contains(stdio_view(run(m, ["help"])), "Buttons row")
}

# Junk is loud and changes no game state: empty, unknown, extra
# arguments, a bad card and a bad cpu setting all refuse, count no
# step and move no card; a shouted valid command still works.
expect {
    m = run(init(7), ["solo"])
    junk = ["", "frobnicate", "play QS extra", "solo junk", "cpu maybe", "as n junk", "next junk", "pass 1X 2C 3C", "hint please"]
    refused = List.map(junk, |line| run(m, [line]))
    List.all(refused, |r| Str.contains(r.last_msg, "ERROR:"))
    and List.all(refused, |r| r.hands == m.hands and r.scores == m.scores and r.steps == m.steps and r.journal == m.journal and r.debt == m.debt and r.phase == m.phase)
    and run(m, [""]).last_msg == "ERROR: empty_command (try help; the Buttons row lists exact commands)"
    and Str.contains(run(m, ["HINT"]).last_msg, "HINT pass")
}

# Hint and auto are capped and charged: hint +1 debt, auto +2, the
# fourth assist spends the cap and the fifth is refused with the
# buttons withdrawn, and the debt lands in the hand's score.
expect {
    m = init(7)
    hinted = run(m, ["hint"])
    capped = run(m, ["hint", "hint", "hint", "hint"])
    fifth = run(capped, ["hint"])
    autoed = run(init(7), ["solo", "auto"])
    scored = end_hand({ ..pass_all(init(7)), taken: [10, 10, 6, 0], debt: [3, 0, 0, 0], tricks: 13, target: 1000 })
    at(hinted.debt, 0) == 1 and at(hinted.assists, 0) == 1 and hinted.hands == m.hands
    and at(capped.debt, 0) == 4 and at(capped.assists, 0) == 4
    and Str.contains(fifth.last_msg, "ERROR: assist_cap_reached")
    and fifth.debt == capped.debt and fifth.steps == capped.steps
    and !Str.contains(stdio_view(capped), "[hint]")
    and at(autoed.debt, 0) == 2 and at(autoed.assist_total, 0) == 1
    and scored.scores == [13, 10, 6, 0]
    and !Str.contains(records(hinted), "HINT pass")
    and Str.contains(records(hinted), "HINT (private)")
}

# GOAL, DANGER and GRADE lines ride every view, heat rises with the
# hand, and the CPU sharpens with it: a spade flush lead and a
# highest-card shed when forced to win, neither at heat 1.
expect {
    m = run(init(7), ["solo", "auto"])
    m_view = stdio_view(m)
    base = pass_all(init(7))
    flush_hand = [parse_card("3S"), parse_card("5C"), parse_card("9D")]
    calm = { ..base, hands: RocList.replace_at(base.hands, 0, flush_hand), trick: [], tricks: 3, turn: 0, hand_no: 1, scores: [0, 0, 0, 0], target: 100 }
    hot = { ..calm, hand_no: 3 }
    forced = { ..base, hands: RocList.replace_at(base.hands, 0, [parse_card("KC"), parse_card("QC")]), trick: [{ seat: 3, card: parse_card("9C") }], tricks: 3, turn: 0 }
    Str.contains(m_view, "GOAL: lowest score wins")
    and Str.contains(m_view, "DANGER: QS")
    and Str.contains(m_view, "closest to target")
    and Str.contains(m_view, "GRADE: provisional")
    and heat(init(7)) == 1 and heat(hot) == 3
    and cpu_pick(calm, 0) == parse_card("5C")
    and cpu_pick(hot, 0) == parse_card("3S")
    and cpu_pick(forced, 0) == parse_card("KC")
}

# Win and lose played to completion with button labels: the last
# trick is led with the bare [2C] label, the CPU seats finish it, the
# grade lands, and [next] rematches keeping target and CPU setting.
# Split per clause so a failure names the clause that broke. The last
# trick is all clubs, so taken is unchanged: won adds [0, 13, 13, 0]
# to [0, 90, 90, 90], lost adds [13, 13, 0, 0] to [90, 0, 90, 90].
expect {
    base = pass_all(init(7))
    last_hands = [[two_of_clubs], [parse_card("3C")], [parse_card("4C")], [parse_card("5C")]]
    win_start = { ..base, hands: last_hands, scores: [0, 90, 90, 90], taken: [0, 13, 13, 0], tricks: 12, trick: [], turn: 0, viewer: "n", cpu: Bool.True, broken: Bool.True, target: 100 }
    won = run(win_start, ["2C"])
    won.phase == "over" and won.winners == [0] and won.scores == [0, 103, 103, 90]
}

expect {
    base = pass_all(init(7))
    last_hands = [[two_of_clubs], [parse_card("3C")], [parse_card("4C")], [parse_card("5C")]]
    win_start = { ..base, hands: last_hands, scores: [0, 90, 90, 90], taken: [0, 13, 13, 0], tricks: 12, trick: [], turn: 0, viewer: "n", cpu: Bool.True, broken: Bool.True, target: 100 }
    won = run(win_start, ["2C"])
    Str.contains(won.last_msg, "GRADE: S for n (won by 90")
}

expect {
    base = pass_all(init(7))
    last_hands = [[two_of_clubs], [parse_card("3C")], [parse_card("4C")], [parse_card("5C")]]
    win_start = { ..base, hands: last_hands, scores: [0, 90, 90, 90], taken: [0, 13, 13, 0], tricks: 12, trick: [], turn: 0, viewer: "n", cpu: Bool.True, broken: Bool.True, target: 100 }
    won = run(win_start, ["2C"])
    Str.contains(stdio_view(won), "Buttons: [next] [reset] [help]")
}

expect {
    base = pass_all(init(7))
    last_hands = [[two_of_clubs], [parse_card("3C")], [parse_card("4C")], [parse_card("5C")]]
    win_start = { ..base, hands: last_hands, scores: [0, 90, 90, 90], taken: [0, 13, 13, 0], tricks: 12, trick: [], turn: 0, viewer: "n", cpu: Bool.True, broken: Bool.True, target: 100 }
    lose_start = { ..win_start, scores: [90, 0, 90, 90], taken: [13, 13, 0, 0] }
    lost = run(lose_start, ["2C"])
    lost.phase == "over" and lost.winners == [1] and lost.scores == [103, 13, 90, 90]
    and Str.contains(lost.last_msg, "GRADE: D for n (lost by 90")
}

expect {
    base = pass_all(init(7))
    last_hands = [[two_of_clubs], [parse_card("3C")], [parse_card("4C")], [parse_card("5C")]]
    win_start = { ..base, hands: last_hands, scores: [0, 90, 90, 90], taken: [0, 13, 13, 0], tricks: 12, trick: [], turn: 0, viewer: "n", cpu: Bool.True, broken: Bool.True, target: 100 }
    won = run(win_start, ["2C"])
    rematch = run(won, ["next"])
    rematch.seed == 8 and rematch.target == 100 and rematch.cpu and rematch.phase == "pass"
    and List.all([1, 2, 3], |s| List.len(list_at(rematch.passed, s)) == 3)
    and run(won, ["hint"]).last_msg == "ERROR: match_over_use_next"
}

# A whole solo match at a short target plays out to a decided winner
# through typed commands alone, and the deal clears the last trick.
expect {
    m = finish_solo(run(init(7), ["new 7 26", "solo"]), 200)
    low = List.fold(m.scores, at(m.scores, 0), |acc, s| if s < acc { s } else { acc })
    top = List.fold(m.scores, 0, |acc, s| if s > acc { s } else { acc })
    hand2 = autoplay(pass_all(init(7)), 52)
    m.phase == "over" and top >= 26
    and m.winners == List.keep_if(RocList.indices(4), |s| at(m.scores, s) == low)
    and Str.contains(stdio_view(m), "GRADE:")
    and hand2.hand_no == 2 and List.is_empty(hand2.last_trick)
}

# Quit is real: play refuses until reset revives the same setup, and
# the seed can no longer collapse to zero or be ignored.
expect {
    m = run(init(7), ["solo", "quit"])
    refused = run(m, ["auto"])
    revived = run(m, ["reset"])
    m.quit and Str.contains(stdio_view(m), "Buttons: [reset] [help]")
    and Str.contains(refused.last_msg, "ERROR: quit_already")
    and refused.hands == m.hands and refused.steps == m.steps
    and !revived.quit and revived.seed == 7 and revived.cpu and revived.target == 100
    and init(0).seed == 1 and init(1000000007).seed == 1
    and run(init(7), ["new 1000000007"]).seed == 1
    and !(init(7).deck == init(8).deck and init(8).deck == init(9).deck)
}

# Snapshot forgery is bounded: invented taken points, scores past the
# target mid-match, fake winners, a pass out of someone else's dealt
# hand, an over-cap assist debt and a journal revealing the live hand
# all restore as a fresh game instead.
expect {
    m = autoplay(pass_all(init(11)), 6)
    fresh = snapshot(init(0))
    not_dealt = List.first(list_at(m.dealt, 1)) ?? 0
    snapshot(restore(snapshot({ ..m, taken: [26, 0, 0, 0] }))) == fresh
    and snapshot(restore(snapshot({ ..m, scores: [500, 0, 0, 0] }))) == fresh
    and snapshot(restore(snapshot({ ..m, winners: [0] }))) == fresh
    and snapshot(restore(snapshot({ ..m, passed: RocList.replace_at(m.passed, 0, [not_dealt, not_dealt, not_dealt]) }))) == fresh
    and snapshot(restore(snapshot({ ..m, assists: [9, 0, 0, 0], debt: [9, 0, 0, 0], assist_total: [9, 0, 0, 0] }))) == fresh
    and snapshot(restore(snapshot({ ..m, journal: List.append(m.journal, "hand 1 reveal n dealt ${deck_text(hand_of(m, 0))}") }))) == fresh
    and snapshot(restore(snapshot({ ..m, broken: !m.broken }))) == fresh
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# A legacy snapshot without the additive suffix still restores: same
# hands and phase, zero debt and assists, quit off.
expect {
    m = init(7)
    hands_json = Str.join_with(List.map(m.hands, |h| "\"${deck_text(h)}\""), ",")
    legacy = "{\"v\":\"HEARTS1\",\"seed\":7,\"target\":100,\"hand_no\":1,\"hands\":[${hands_json}],\"passed\":[\"\",\"\",\"\",\"\"],\"phase\":\"pass\",\"turn\":0,\"trick\":\"\",\"last_trick\":\"\",\"last_winner\":0,\"tricks\":0,\"broken\":false,\"taken\":[0,0,0,0],\"scores\":[0,0,0,0],\"winners\":[],\"viewer\":\"n\",\"cpu\":false,\"journal\":[],\"steps\":0,\"last_msg\":\"DEAL hand 1 pass 3 left\"}"
    back = restore(legacy)
    back.hands == m.hands and back.phase == "pass" and back.seed == 7
    and back.debt == [0, 0, 0, 0] and back.assists == [0, 0, 0, 0] and !back.quit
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
