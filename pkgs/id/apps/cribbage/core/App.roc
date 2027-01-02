import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import cards.Cards
import kit.Panel
import primitives.Cohort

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
## - `solo` seats a deterministic CPU at `p2` (the human is `p1`, and the
##   viewer is locked so the CPU hand cannot be inspected); `duo`
##   returns to two-seat play. The CPU judges only its own cards, the
##   starter and the public pegging. The view declares its moves as
##   `[Label]` buttons whose labels are the typed commands themselves,
##   the projection previews pegging points and suggests a discard from
##   the viewer's own hand, and text aliases (`d`, `p`, `cpu`, ...) are
##   canonicalised to the logged command before dispatch, so an alias and
##   its canonical form produce the identical model and snapshot.
## - A finished match is graded S-F from `p1`'s side. `restart` keeps
##   the mode and level but deals the next seed, so a revealed deal is
##   never redealt for farming; after a solo win it also raises the CPU
##   level (to 5), whose pegging grows sharper. Typing `new <seed>`
##   still replays a chosen seed deliberately.

Play : { seat : U64, card : U64 }

Model : {
    seed : U64,
    level : U64,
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
init = |seed| new_match(normalize_seed(seed), "p1")

## Seeds live in 1..1000000006, the range restore accepts; a seed that
## reduces to 0 (1000000007 itself, say) becomes 1 instead of a snapshot
## restore would refuse.
normalize_seed : U64 -> U64
normalize_seed = |seed| {
    reduced = seed % 1000000007
    if reduced == 0 { 1 } else { reduced }
}

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        seed: seed,
        level: 1,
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
        difficulty: "normal",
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
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 47)).deck

deck_text : List(U64) -> Str
deck_text = |cards| Str.join_with(List.map(cards, card_name), " ")

commitment : U64, List(U64) -> Str
commitment = |hand_no, cards| Blake3.hash_bytes(Str.to_utf8("cribbage hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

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
    dealt = List.map(RocList.indices(2), |s| sort_cards(List.map(List.keep_if(RocList.indices(12), |k| (pone + k) % 2 == s), |k| List.get(deck, k) ?? 0)))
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
    canon = canonical(model, cmd.command, cmd.args)
    known = List.any(["", "as", "discard", "play", "go", "new", "solo", "duo", "restart", "help", "quit"], |c| c == canon.command)
    arity = if canon.command == "discard" {
        2
    } else if canon.command == "as" or canon.command == "play" or canon.command == "new" {
        1
    } else {
        0
    }
    if !known {
        { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    } else if List.len(canon.args) > arity {
        { ..model, last_msg: "ERROR: extra_arguments ${canon.command}" }
    } else {
        ready = if model.viewer == "solo" { cpu_drive(model) } else { model }
        next = match canon.command {
            "" => ready
            "as" => handle_as(ready, arg(canon.args, 0))
            "discard" => handle_discard(ready, arg(canon.args, 0), arg(canon.args, 1))
            "play" => handle_play(ready, arg(canon.args, 0))
            "go" => { ..ready, last_msg: "ERROR: go_is_automatic" }
            "new" => handle_new(ready, arg(canon.args, 0))
            "solo" => start_solo(ready)
            "duo" => start_duo(ready)
            "restart" => handle_restart(ready)
            "help" => { ..ready, last_msg: help_text }
            "quit" => { ..ready, last_msg: "BYE cribbage" }
            _ => { ..ready, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
        driven = if next.viewer == "solo" { cpu_drive(next) } else { next }
        if cmd.command == "" or Str.starts_with(driven.last_msg, "ERROR") { driven } else { { ..driven, steps: driven.steps + 1 } }
    }
}

## Text aliases canonicalise to the logged command before dispatch, so
## `d AC 2D`, `discard AC 2D` and the `[discard AC 2D]` button all land
## on the identical model, journal and snapshot.
canonical : Model, Str, List(Str) -> { command : Str, args : List(Str) }
canonical = |_model, command, args| {
    if command == "d" or command == "lay" or command == "layaway" or command == "crib" {
        { command: "discard", args: args }
    } else if command == "p" or command == "peg" or command == "card" {
        { command: "play", args: args }
    } else if command == "cpu" or command == "single" or command == "1p" or command == "alone" {
        { command: "solo", args: args }
    } else if command == "2p" or command == "hotseat" or command == "versus" or command == "vs" {
        { command: "duo", args: args }
    } else if command == "restart" or command == "again" or command == "rematch" {
        { command: "restart", args: args }
    } else if command == "h" or command == "?" {
        { command: "help", args: args }
    } else if command == "q" or command == "exit" {
        { command: "quit", args: args }
    } else if command == "view" or command == "viewer" {
        { command: "as", args: args }
    } else {
        { command: command, args: args }
    }
}

help_text : Str
help_text = "COMMANDS: solo (you p1 vs CPU p2, viewer locked) | duo (two seats, as p1|p2|spectator) | discard <card> <card> | play <card> | restart (next seed, same mode and level; level rises after a solo win) | new <seed> (replays that seed) | help | quit. Aliases: d, p, cpu, hotseat, again. Buttons in the view send the same commands; extra arguments are refused. First to 121 wins, loser under 91 skunked, grade S-F for p1. Go is automatic. Cards are rank then suit: AC, 10D or TD, QS, 5H"

## A fresh match against the CPU: the human is `p1`, the CPU `p2`. The
## viewer string carries the mode. Switching seats deals the next seed,
## so hands seen in one mode cannot be farmed in the other, and the
## level is preserved.
start_solo : Model -> Model
start_solo = |model| {
    fresh = new_match(normalize_seed(model.seed + 1), "solo")
    { ..fresh, level: model.level, last_msg: "SOLO you are p1 vs CPU p2 level ${U64.to_str(model.level)}, first to 121. ${fresh.last_msg}" }
}

start_duo : Model -> Model
start_duo = |model| {
    fresh = new_match(normalize_seed(model.seed + 1), "p1")
    { ..fresh, level: model.level, last_msg: "DUO two seats, switch with as p1 / as p2. ${fresh.last_msg}" }
}

## Restart keeps the mode and level but deals the next seed, so the
## reveal at the show or game over cannot be farmed by redealing a
## memorised deck. After a solo win the CPU level rises, to 5.
handle_restart : Model -> Model
handle_restart = |model| {
    level = if model.viewer == "solo" and model.phase == "over" and model.winner == 0 and model.level < 5 { model.level + 1 } else { model.level }
    fresh = new_match(normalize_seed(model.seed + 1), model.viewer)
    { ..fresh, level: level, last_msg: "RESTART level ${U64.to_str(level)} ${fresh.last_msg}" }
}

handle_as : Model, Str -> Model
handle_as = |model, who| {
    named = if who == "P1" { "p1" } else if who == "P2" { "p2" } else if who == "Spectator" or who == "SPECTATOR" { "spectator" } else { who }
    if model.viewer == "solo" {
        { ..model, last_msg: "ERROR: solo_viewer_locked" }
    } else if seat_index(named) < max_seats or named == "spectator" {
        { ..model, viewer: named, last_msg: "VIEWER ${named}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, text| {
    seed = RocText.digits_u64_or(text, 12, 0)
    if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(normalize_seed(seed), model.viewer)
        { ..fresh, level: model.level, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

acting_seat : Model -> U64
acting_seat = |model| if model.viewer == "solo" { 0 } else { seat_index(model.viewer) }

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
    } else if !(List.contains(hand, a)) or !(List.contains(hand, b)) {
        { ..model, last_msg: "ERROR: not_in_hand" }
    } else {
        rest = List.keep_if(hand, |c| c != a and c != b)
        laid = log(
            { ..model, kept: RocList.replace_at(model.kept, seat, rest), hands: RocList.replace_at(model.hands, seat, rest), crib: sort_cards(List.concat(model.crib, [a, b])) },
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
        scored = log({ ..model, scores: RocList.replace_at(model.scores, seat, total) }, "${seat_name(seat)} +${U64.to_str(points)} ${why} (${U64.to_str(total)})")
        if total >= game_target { finish(scored, seat) } else { scored }
    }
}

## The match grade from `p1`'s side, every letter reachable: a win is
## S (skunk), A, B or C by the loser's score; a loss is D (close), E
## or F (skunked) by `p1`'s score.
grade_of : List(U64), U64 -> Str
grade_of = |scores, winner| {
    if winner == 0 {
        if at(scores, 1) < skunk_line { "S" } else if at(scores, 1) < 101 { "A" } else if at(scores, 1) < 111 { "B" } else { "C" }
    } else {
        if at(scores, 0) >= 111 { "D" } else if at(scores, 0) >= skunk_line { "E" } else { "F" }
    }
}

finish : Model, U64 -> Model
finish = |model, seat| {
    loser = at(model.scores, 1 - seat)
    skunk = if loser < skunk_line { " skunk" } else { "" }
    over = reveal({ ..model, phase: "over", winner: seat })
    logged = log(over, "game over, ${seat_name(seat)} won ${scores_text(over.scores)}${skunk} grade ${grade_of(over.scores, seat)}")
    { ..logged, last_msg: "OVER ${seat_name(seat)} won ${scores_text(over.scores)}${skunk} grade ${grade_of(over.scores, seat)}" }
}

## The journal's reveal of the hand: the deck checked against its
## commitment and both original hands.
reveal : Model -> Model
reveal = |model| {
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    lines = List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], List.map(RocList.indices(2), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}"))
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
    same = List.fold(RocList.indices(n), { n: 0, open: Bool.True }, |acc, i| if acc.open and crib_rank(List.get(cards, n - 1 - i) ?? 0) == last_rank { { n: acc.n + 1, open: Bool.True } } else { { n: acc.n, open: Bool.False } }).n
    pair_points = if same == 2 { 2 } else if same == 3 { 6 } else if same >= 4 { 12 } else { 0 }
    run_len = List.fold(RocList.indices(n + 1), 0, |best, len| if len >= 3 and is_run(List.take_last(cards, len)) { len } else { best })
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
    subset = |mask| List.fold(RocList.indices(5), [], |acc, i| if U64.bitwise_and(mask, List.get(bits, i) ?? 0) != 0 { List.append(acc, List.get(all, i) ?? 0) } else { acc })
    subsets = List.map(List.map(RocList.indices(31), |m| m + 1), subset)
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
    } else if !(List.contains(hand_of(model, seat), card)) {
        { ..model, last_msg: "ERROR: not_in_hand" }
    } else if model.count + pip(card) > 31 {
        { ..model, last_msg: "ERROR: count_over_31" }
    } else {
        count = model.count + pip(card)
        sequence = List.append(model.sequence, { seat: seat, card: card })
        played = log(
            {
                ..model,
                hands: RocList.replace_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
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
    folded = List.fold(counts, { model: model, notes: [] }, |acc, c| {
        if acc.model.phase == "over" {
            acc
        } else {
            got = score_hand(c.cards, up, c.crib)
            shown = log(acc.model, "show ${seat_name(c.seat)} ${c.label} ${deck_text(c.cards)} with ${card_name(up)}: ${got.note} = ${U64.to_str(got.points)}")
            { model: award(shown, c.seat, got.points, c.label), notes: List.append(acc.notes, "${seat_name(c.seat)} ${c.label} +${U64.to_str(got.points)} (${got.note})") }
        }
    })
    counted = folded.model
    breakdown = Str.join_with(folded.notes, "; ")
    if counted.phase == "over" {
        { ..counted, last_msg: "SHOW hand ${U64.to_str(model.hand_no)}: ${breakdown}. ${counted.last_msg}" }
    } else {
        revealed = reveal(counted)
        next = deal(revealed)
        { ..next, last_msg: "SHOW hand ${U64.to_str(model.hand_no)}: ${breakdown}; ${scores_text(counted.scores)}. ${next.last_msg}" }
    }
}

# --- CPU seat and guidance -------------------------------------------------------

## Rough crib value of a laid-away pair, in points: a pair, a fifteen or
## a five (a ten completes it), touching ranks, one suit, a five.
crib_pair_points : U64, U64 -> U64
crib_pair_points = |a, b| {
    ra = crib_rank(a)
    rb = crib_rank(b)
    gap = if ra > rb { ra - rb } else { rb - ra }
    (if ra == rb { 2 } else { 0 })
    + (if pip(a) + pip(b) == 15 { 2 } else { 0 })
    + (if pip(a) + pip(b) == 5 { 2 } else { 0 })
    + (if gap == 1 { 1 } else { 0 })
    + (if suit(a) == suit(b) { 1 } else { 0 })
    + (if ra == 5 or rb == 5 { 1 } else { 0 })
}

## The pair to lay away: the keep with the best average show over every
## starter the seat has not seen, nudged by the crib pair's value toward
## the crib's owner and away from the opponent's. Uses only the seat's
## own six cards, so the CPU and the human tip play fair.
best_discard : Model, U64 -> { a : U64, b : U64, keep_sum : U64 }
best_discard = |model, seat| {
    hand = hand_of(model, seat)
    start = { a: at(hand, 0), b: at(hand, 1), keep_sum: 0, value: 0 }
    best = List.fold(RocList.indices(List.len(hand)), start, |acc, i| List.fold(RocList.indices(List.len(hand)), acc, |acc2, j| {
        if j <= i {
            acc2
        } else {
            a = at(hand, i)
            b = at(hand, j)
            keep = List.keep_if(hand, |c| c != a and c != b)
            keep_sum = List.fold(List.keep_if(RocList.indices(52), |c| !(List.contains(hand, c))), 0, |sum, up| sum + score_hand(keep, up, Bool.False).points)
            crib = crib_pair_points(a, b) * 23
            mine = dealer_of(model.hand_no) == seat
            value = keep_sum + 500 + (if mine { crib } else { 0 }) - (if mine { 0 } else { crib })
            if value > acc2.value { { a: a, b: b, keep_sum: keep_sum, value: value } } else { acc2 }
        }
    }))
    { a: best.a, b: best.b, keep_sum: best.keep_sum }
}

## The CPU's pegging card: take the points on offer, favour a count the
## human probably cannot answer, shed low cards, and avoid leaving 5,
## 10 or 21 (a ten then makes fifteen or thirty-one) or breaking a pair
## for nothing. The answer estimate uses only the unseen pool (every
## card but the CPU's own, the starter and the public pegging), never
## the human's hand, and the caution weights rise with the level.
cpu_card : Model -> U64
cpu_card = |model| {
    hand = hand_of(model, 1)
    unseen = List.keep_if(RocList.indices(52), |c| !(List.contains(hand, c)) and c != starter(model) and !(List.any(model.pegged, |p| p.card == c)))
    start = { card: List.first(legal_cards(model, 1)) ?? 52, value: 0 }
    List.fold(legal_cards(model, 1), start, |acc, card| {
        count = model.count + pip(card)
        got = peg_points(List.append(List.map(model.sequence, |p| p.card), card), count)
        playable = List.len(List.keep_if(unseen, |c| count + pip(c) <= 31))
        go_bonus = if List.is_empty(unseen) { 0 } else { (List.len(unseen) - playable) * (10 + model.level * 5) / List.len(unseen) }
        trap = if count == 5 or count == 10 or count == 21 { 4 + model.level * 2 } else { 0 }
        breaks_pair = if got.points == 0 and List.any(hand, |c| c != card and crib_rank(c) == crib_rank(card)) { 2 + model.level * 2 } else { 0 }
        value = 1000 + got.points * 20 + go_bonus + (10 - pip(card)) - trap - breaks_pair
        if value > acc.value { { card: card, value: value } } else { acc }
    }).card
}

cpu_pending : Model -> Bool
cpu_pending = |model| model.viewer == "solo" and model.phase != "over" and ((model.phase == "discard" and List.is_empty(list_at(model.kept, 1))) or (model.phase == "peg" and model.turn == 1))

## One CPU action, through the same checked handlers a seat uses; the
## discard stays hidden, the pegging card is public as usual.
cpu_step : Model -> { model : Model, note : Str }
cpu_step = |model| {
    if model.phase == "discard" {
        pair = best_discard(model, 1)
        moved = handle_discard({ ..model, viewer: "p2" }, card_name(pair.a), card_name(pair.b))
        note = if Str.starts_with(moved.last_msg, "ERROR") {
            moved.last_msg
        } else if moved.phase == "discard" {
            "CPU p2 lays away two (hidden)"
        } else {
            "CPU p2 lays away two (hidden). ${moved.last_msg}"
        }
        { model: { ..moved, viewer: "solo" }, note: note }
    } else {
        moved = handle_play({ ..model, viewer: "p2" }, card_name(cpu_card(model)))
        { model: { ..moved, viewer: "solo" }, note: moved.last_msg }
    }
}

solo_prompt : Model -> Str
solo_prompt = |model| {
    if model.phase == "over" {
        " | game over: restart for the next seed (level rises after a solo win), new <seed> to replay a seed"
    } else if model.phase == "discard" {
        " | your move: discard two cards"
    } else if model.phase == "peg" and model.turn == 0 {
        " | your move: play a legal card, count ${U64.to_str(model.count)}"
    } else {
        ""
    }
}

## Drive the CPU until the human is to act or the game ends, keeping the
## human's own result and every CPU move in the message, so a show, a
## deal and the next discard never bury what just scored.
cpu_drive : Model -> Model
cpu_drive = |model| {
    folded = List.fold(RocList.indices(40), { model: model, notes: [], done: Bool.False }, |acc, _| {
        if acc.done or !(cpu_pending(acc.model)) {
            acc
        } else {
            step = cpu_step(acc.model)
            { model: step.model, notes: List.append(acc.notes, step.note), done: Str.starts_with(step.note, "ERROR") }
        }
    })
    if List.is_empty(folded.notes) {
        folded.model
    } else {
        parts = if model.last_msg == "" { folded.notes } else { List.concat([model.last_msg], folded.notes) }
        { ..folded.model, last_msg: "${Str.join_with(parts, " | ")}${solo_prompt(folded.model)}" }
    }
}

# --- Projection ----------------------------------------------------------------

plays_line : List(Play) -> Str
plays_line = |plays| if List.is_empty(plays) { "(none)" } else { Str.join_with(List.map(plays, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }

## The lines one viewer may see: only that seat's hand, never the crib
## before the show.
need : U64 -> U64
need = |score| if score >= game_target { 0 } else { game_target - score }

## The race in one line: distance to 121 for both seats, who leads, the
## skunk line, and the closing stretch when someone is nearly home.
goal_line : Model -> Str
goal_line = |model| {
    s0 = at(model.scores, 0)
    s1 = at(model.scores, 1)
    leader = if s0 == s1 { "; level" } else if s0 > s1 { "; p1 leads by ${U64.to_str(s0 - s1)}" } else { "; p2 leads by ${U64.to_str(s1 - s0)}" }
    closing = if model.phase != "over" and (need(s0) <= 20 or need(s1) <= 20) { "; closing stretch" } else { "" }
    danger = if model.phase != "over" and need(s1) <= 10 and need(s1) <= need(s0) {
        "; DANGER: p2 is within ${U64.to_str(need(s1))} of winning"
    } else if model.phase != "over" and need(s0) <= 10 {
        "; DANGER: p1 is within ${U64.to_str(need(s0))} of winning"
    } else {
        ""
    }
    cpu = if model.viewer == "solo" { "; CPU level ${U64.to_str(model.level)}" } else { "" }
    "GOAL: first to ${U64.to_str(game_target)} wins at once, loser under ${U64.to_str(skunk_line)} skunked, grade S-F for p1; p1 needs ${U64.to_str(need(s0))}, p2 needs ${U64.to_str(need(s1))}${leader}${closing}${danger}${cpu}"
}

## Each legal pegging card with the count it makes and the points it
## scores right now, so the choice is informed before it is played.
peg_preview : Model, U64 -> Str
peg_preview = |model, seat| Str.join_with(List.map(legal_cards(model, seat), |card| {
    count = model.count + pip(card)
    got = peg_points(List.append(List.map(model.sequence, |p| p.card), card), count)
    if got.points > 0 { "${card_name(card)} to ${U64.to_str(count)} (+${U64.to_str(got.points)} ${got.why})" } else { "${card_name(card)} to ${U64.to_str(count)}" }
}), "; ")

projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = if viewer == "solo" { 0 } else { seat_index(viewer) }
    up = starter(model)
    up_text = if up < 52 { card_name(up) } else { "not cut yet" }
    counts = "cards held: p1=${U64.to_str(List.len(hand_of(model, 0)))} p2=${U64.to_str(List.len(hand_of(model, 1)))} crib=${U64.to_str(List.len(model.crib))}"
    public = [
        goal_line(model),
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
        prompt = if model.phase == "over" {
            ["game over: ${seat_name(model.winner)} won ${scores_text(model.scores)} grade ${grade_of(model.scores, model.winner)}; restart = next seed (level rises after a solo win), new <seed> = replay a seed, solo/duo switches seats"]
        } else if model.phase == "discard" and List.is_empty(list_at(model.kept, idx)) {
            best = best_discard(model, idx)
            keep = List.keep_if(hand, |c| c != best.a and c != best.b)
            tenths = best.keep_sum * 10 / 46
            crib_text = if dealer_of(model.hand_no) == idx { "the crib is yours: feed it" } else { "the crib is ${seat_name(dealer_of(model.hand_no))}'s: starve it" }
            [
                "lay away two cards: discard <card> <card>",
                "tip: discard ${card_name(best.a)} ${card_name(best.b)} keeps ${deck_text(keep)} (avg hand ${U64.to_str(tenths / 10)}.${U64.to_str(tenths % 10)} over starters, before pegging)",
                "${crib_text}; or discard any two you like",
            ]
        } else if model.phase == "discard" {
            ["waiting for ${seat_name(1 - idx)} to lay away"]
        } else if model.phase == "peg" and model.turn == idx {
            [
                "your turn, legal: ${peg_preview(model, idx)}",
                "aim for fifteen, thirty-one, pairs and runs; go / last card +1 is automatic",
            ]
        } else if model.phase == "peg" {
            ["waiting for ${seat_name(model.turn)} to play; go is automatic"]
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

## The moves this viewer may make, declared as `[Label]` buttons at the
## head of the view message; each label is the canonical command itself,
## so a click and the typed command are the same move. Only the
## viewer's own cards ever appear here.
buttons_line : Model -> Str
buttons_line = |model| {
    idx = acting_seat(model)
    action = if model.phase == "over" {
        ["[restart]"]
    } else if model.phase == "discard" and idx < max_seats and List.is_empty(list_at(model.kept, idx)) {
        best = best_discard(model, idx)
        suggested = "[discard ${card_name(best.a)} ${card_name(best.b)}]"
        if model.viewer == "solo" { [suggested] } else { [suggested, "[as ${seat_name(1 - idx)}]"] }
    } else if model.phase == "discard" and idx < max_seats and model.viewer != "solo" {
        ["[as ${seat_name(1 - idx)}]"]
    } else if model.phase == "peg" and model.turn == idx {
        List.map(legal_cards(model, idx), |card| "[play ${card_name(card)}]")
    } else if model.phase == "peg" and idx < max_seats and model.viewer != "solo" {
        ["[as ${seat_name(model.turn)}]"]
    } else if idx >= max_seats {
        ["[as p1]", "[as p2]"]
    } else {
        []
    }
    mode = if model.viewer == "solo" { "[duo]" } else { "[solo]" }
    tail = if model.phase == "over" { [mode, "[help]", "[quit]"] } else { [mode, "[help]", "[restart]", "[quit]"] }
    Str.join_with(List.concat(action, tail), " ")
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| Panel.seated_table({ title: "Cribbage", app_id: "cribbage", viewer: model.viewer, message: "${buttons_line(model)} ${model.last_msg}", table: projection(model, model.viewer), journal: model.journal, status: status_line(model), width, height })

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), "${buttons_line(model)} ${model.last_msg}")

# --- Records, snapshot, restore ------------------------------------------------

## Records carry only public facts: counts, the starter once cut, the
## pegging, scores, the commitment and the journal, whose hands and crib
## appear only in the show and the reveal.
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
    { key: "app_id", value: RocJson.String("cribbage") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "level", value: num(model.level) },
    { key: "grade", value: RocJson.String(if model.phase == "over" { grade_of(model.scores, model.winner) } else { "" }) },
    { key: "hand", value: num(model.hand_no) },
    { key: "dealer", value: RocJson.String(seat_name(dealer_of(model.hand_no))) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "starter", value: RocJson.String(if starter(model) < 52 { card_name(starter(model)) } else { "" }) },
    { key: "count", value: num(model.count) },
    { key: "sequence", value: RocJson.String(plays_line(model.sequence)) },
    { key: "pegged", value: RocJson.String(plays_line(model.pegged)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(RocList.indices(2), |s| num(List.len(hand_of(model, s))))) },
    { key: "crib_size", value: num(List.len(model.crib)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cribbage") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.from_strings(seat_names) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { seat_name(model.winner) } else { "in_progress" }) },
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
    { key: "v", value: RocJson.String("CRIBBAGE1") },
    { key: "seed", value: num(model.seed) },
    { key: "level", value: num(model.level) },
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
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

same_cards : List(U64), List(U64) -> Bool
same_cards = |a, b| sort_cards(a) == sort_cards(b) and distinct(a) == List.len(a) and distinct(b) == List.len(b)

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment, the starter and the six cards each seat was dealt are
## always the dealer's own. The crib and the count are derived again from
## the kept hands and the play, and the snapshot is refused unless every
## card a seat holds, kept or played came from its own deal and the
## scores and phase are reachable: no pegging before the cut, both
## laid away means the starter is cut, a winner's total is within one
## award of 121 with the loser below it, and no score outruns what the
## hands played could have paid. `level` is additive: a legacy
## snapshot without it restores at level 1. A solo snapshot with the
## CPU to move is driven at once, so no view ever waits on the CPU.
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
        if RocJson.get_string_or(obj, "v", "") != "CRIBBAGE1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            hand_no = RocJson.get_u64_or(obj, "hand_no", 0)
            phase = RocJson.get_string_or(obj, "phase", "")
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or !List.any(["discard", "peg", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, "p1"), hand_no: hand_no - 1 })
                kept = List.map(RocJson.get_array_or(obj, "kept", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                hands = List.map(RocJson.get_array_or(obj, "hands", []), |v| parse_cards(RocJson.as_string_or(v, "")))
                sequence = parse_plays(RocJson.get_string_or(obj, "sequence", ""))
                pegged = parse_plays(RocJson.get_string_or(obj, "pegged", ""))
                scores = List.map(RocJson.get_array_or(obj, "scores", []), |v| json_num(v))
                winner = RocJson.get_u64_or(obj, "winner", max_seats)
                turn = RocJson.get_u64_or(obj, "turn", 0)
                deal_of = |s| list_at(dealt.dealt, s)
                played_by = |s| List.map(List.keep_if(pegged, |p| p.seat == s), |p| p.card)
                laid = |s| !(List.is_empty(list_at(kept, s)))
                shape_ok = List.len(kept) == 2 and List.len(hands) == 2 and List.len(scores) == 2 and turn < 2
                seat_ok = |s| {
                    if laid(s) {
                        List.len(list_at(kept, s)) == 4 and List.all(list_at(kept, s), |c| List.contains(deal_of(s), c)) and same_cards(List.concat(list_at(hands, s), played_by(s)), list_at(kept, s))
                    } else {
                        phase == "discard" and same_cards(list_at(hands, s), deal_of(s)) and List.is_empty(played_by(s))
                    }
                }
                crib = sort_cards(List.fold(List.keep_if(RocList.indices(2), laid), [], |acc, s| List.concat(acc, List.keep_if(deal_of(s), |c| !(List.contains(list_at(kept, s), c))))))
                count = List.fold(sequence, 0, |acc, p| acc + pip(p.card))
                tail_ok = List.len(sequence) <= List.len(pegged) and List.take_last(pegged, List.len(sequence)) == sequence and count <= 31
                over_ok = if phase == "over" { winner < 2 and at(scores, winner) >= game_target and at(scores, winner) <= 149 and at(scores, 1 - winner) < game_target } else { winner == max_seats and List.all(scores, |s| s < game_target) }
                peg_ok = phase == "discard" or (laid(0) and laid(1))
                discard_ok = phase != "discard" or (List.is_empty(pegged) and List.is_empty(sequence) and !(laid(0) and laid(1)) and turn == pone_of(hand_no))
                score_ok = List.all(scores, |s| s <= 90 * hand_no)
                heels_ok = phase != "over" or !(List.is_empty(pegged)) or (crib_rank(List.get(dealt.deck, 12) ?? 52) == 11 and winner == dealer_of(hand_no))
                turn_ok = phase != "peg" or List.any(list_at(hands, turn), |c| count + pip(c) <= 31)
                if !turn_ok or !shape_ok or !(seat_ok(0)) or !(seat_ok(1)) or !tail_ok or !over_ok or !peg_ok or !discard_ok or !score_ok or !heels_ok {
                    init(0)
                } else {
                    level_raw = RocJson.get_u64_or(obj, "level", 1)
                    restored = {
                        ..dealt,
                        level: if level_raw == 0 { 1 } else if level_raw > 5 { 5 } else { level_raw },
                        kept: List.map(kept, sort_cards),
                        hands: List.map(hands, sort_cards),
                        crib: crib,
                        phase: phase,
                        turn: turn,
                        count: count,
                        sequence: sequence,
                        pegged: pegged,
                        last_player: RocJson.get_u64_or(obj, "last_player", 0) % 2,
                        scores: scores,
                        winner: winner,
                        viewer: if seat_index(viewer) < max_seats or viewer == "spectator" or viewer == "solo" { viewer } else { "p1" },
                        journal: Panel.journal_read(obj, max_journal),
                        steps: RocJson.get_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY cribbage")),
                    }
                    if restored.viewer == "solo" { cpu_drive(restored) } else { restored }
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

## Each seat lays away the first two cards of its hand.
lay_away : Model -> Model
lay_away = |model| List.fold(RocList.indices(2), model, |acc, s| {
    h = hand_of(acc, s)
    run(acc, ["as ${seat_name(s)}", "discard ${card_name(at(h, 0))} ${card_name(at(h, 1))}"])
})

## The seat on turn plays its first legal card, up to `count` times, within
## the current hand.
autopeg : Model, U64 -> Model
autopeg = |model, count| List.fold(RocList.indices(count), model, |m, _| {
    if m.phase == "peg" and m.hand_no == model.hand_no {
        card = List.first(legal_cards(m, m.turn)) ?? 52
        run(m, ["as ${seat_name(m.turn)}", "play ${card_name(card)}"])
    } else {
        m
    }
})

## Play a solo match out: the human lays away the first two cards and
## pegs the first legal card; the CPU answers inside `update`.
solo_auto : Model, U64 -> Model
solo_auto = |model, count| List.fold(RocList.indices(count), model, |m, _| {
    if m.phase == "over" {
        m
    } else if m.phase == "discard" {
        h = hand_of(m, 0)
        run(m, ["discard ${card_name(at(h, 0))} ${card_name(at(h, 1))}"])
    } else if m.phase == "peg" and m.turn == 0 {
        card = List.first(legal_cards(m, 0)) ?? 52
        run(m, ["play ${card_name(card)}"])
    } else {
        m
    }
})

## The pegging button a button-only player presses: the legal card
## scoring most right now, or (weak) least, shedding the highest card
## on a tie. The discard button is the suggested pair, so a match
## played this way uses only labels the view declares.
button_card : Model, Bool -> U64
button_card = |model, strong| {
    start = { card: List.first(legal_cards(model, 0)) ?? 52, value: if strong { 0 } else { 99 } }
    List.fold(legal_cards(model, 0), start, |acc, card| {
        count = model.count + pip(card)
        got = peg_points(List.append(List.map(model.sequence, |p| p.card), card), count)
        better = if strong { got.points > acc.value } else { got.points < acc.value or (got.points == acc.value and pip(card) > pip(acc.card)) }
        if better { { card: card, value: got.points } } else { acc }
    }).card
}

button_auto : Model, U64, Bool -> Model
button_auto = |model, count, strong| List.fold(RocList.indices(count), model, |m, _| {
    if m.phase == "over" {
        m
    } else if m.phase == "discard" {
        best = best_discard(m, 0)
        run(m, ["discard ${card_name(best.a)} ${card_name(best.b)}"])
    } else if m.phase == "peg" and m.turn == 0 {
        run(m, ["play ${card_name(button_card(m, strong))}"])
    } else {
        m
    }
})

test_cards : Str -> List(U64)
test_cards = |text| parse_cards(text)

score_of : Str, Str, Bool -> U64
score_of = |hand, up, is_crib| score_hand(test_cards(hand), parse_card(up), is_crib).points

peg_of : Str -> { points : U64, why : Str }
peg_of = |text| {
    played = test_cards(text)
    peg_points(played, List.fold(played, 0, |acc, c| acc + pip(c)))
}

expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"

# Cards: names round-trip; the ace is low and court cards count ten.
expect List.all(RocList.indices(52), |c| parse_card(card_name(c)) == c)
expect crib_rank(parse_card("AC")) == 1 and pip(parse_card("AC")) == 1 and pip(parse_card("KD")) == 10 and crib_rank(parse_card("JH")) == 11 and pip(parse_card("5S")) == 5

# The show: the 29 hand, a nothing hand, flushes in a hand and a crib, a
# double run of four, and nobs.
expect score_hand(test_cards("5C 5D 5S JH"), parse_card("5H"), Bool.False) == { points: 29, note: "fifteens 16, pairs 12, nobs 1" }
expect score_hand(test_cards("2C 4D 6S 8H"), parse_card("KC"), Bool.False) == { points: 0, note: "nineteen" }
expect score_of("2H 4H 6H 8H", "KC", Bool.False) == 4 and score_of("2H 4H 6H 8H", "KC", Bool.True) == 0
expect score_of("2H 4H 6H 8H", "KH", Bool.False) == 5 and score_of("2H 4H 6H 8H", "KH", Bool.True) == 5
expect score_hand(test_cards("3C 4D 5S 5H"), parse_card("6C"), Bool.False) == { points: 14, note: "fifteens 4, pairs 2, runs 8" }
expect score_hand(test_cards("JC 2D 4S 9H"), parse_card("KC"), Bool.False) == { points: 3, note: "fifteens 2, nobs 1" }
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
    seed = List.fold(RocList.indices(400), 0, |found, i| if found == 0 and crib_rank(List.get(shuffled(i + 2, 1), 12) ?? 0) == 11 { i + 2 } else { found })
    m = lay_away(init(seed))
    seed > 0 and at(m.scores, 0) == 2 and at(m.scores, 1) == 0 and Str.contains(m.last_msg, "his heels p1 +2")
}

# Pegging over 31 is refused; when neither seat can play the last to play
# scores one for the go and the other seat leads the next count.
expect {
    base = lay_away(init(42))
    over = { ..base, hands: [test_cards("KC"), test_cards("KD 9S")], count: 25, sequence: [], turn: 1 }
    go = { ..base, hands: [test_cards("KC"), test_cards("5D 9S")], count: 20, sequence: [], turn: 1, scores: [0, 0] }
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
    hit = { ..base, hands: [test_cards("KC 2H"), test_cards("AC 3D")], count: 30, sequence: [], turn: 1, scores: [0, 0] }
    after = run(hit, ["as p2", "play AC"])
    after.scores == [0, 2] and after.count == 0 and after.turn == 0
}

# Reaching 121 ends the game at once; a loser below 91 is skunked.
expect {
    base = lay_away(init(42))
    near = { ..base, hands: [test_cards("2H"), test_cards("KD 3S")], count: 5, sequence: [{ seat: 0, card: parse_card("5C") }], turn: 1, scores: [80, 119] }
    close = { ..near, scores: [95, 119] }
    won = run(near, ["as p2", "play KD"])
    won.phase == "over"
    and won.winner == 1
    and won.last_msg == "OVER p2 won p1=80 p2=121 skunk grade F"
    and run(close, ["as p2", "play KD"]).last_msg == "OVER p2 won p1=95 p2=121 grade E"
    and run(won, ["as p1", "play 2H"]).last_msg == "ERROR: not_pegging"
}

# A whole hand: the count never passes 31, all eight cards are pegged, the
# show counts both hands and the crib, and the deal passes to p2.
expect {
    m = lay_away(init(42))
    steps = List.fold(RocList.indices(8), [m], |acc, _| List.append(acc, autopeg(List.last(acc) ?? m, 1)))
    last = autopeg(m, 8)
    List.all(steps, |s| s.count <= 31)
    and last.hand_no == 2
    and last.phase == "discard"
    and dealer_of(last.hand_no) == 1
    and List.len(List.keep_if(last.journal, |l| Str.starts_with(l, "show "))) == 3
    and List.any(last.journal, |l| Str.contains(l, "reveal deck ") and Str.contains(l, "commitment ok"))
    and at(last.scores, 0) + at(last.scores, 1) > 0
    and Str.contains(last.last_msg, "SHOW hand 1:")
    and Str.contains(last.last_msg, "crib +")
    and Str.contains(last.last_msg, "DEAL hand 2")
}

# Snapshot and restore keep the game at every step and play on the same;
# a snapshot that moves a card to the other seat is refused.
expect {
    m = lay_away(init(42))
    states = List.fold(RocList.indices(6), [init(42), m], |acc, _| List.append(acc, autopeg(List.last(acc) ?? m, 1)))
    mid = autopeg(m, 3)
    back = restore(snapshot(mid))
    stolen = snapshot({ ..mid, hands: RocList.replace_at(mid.hands, 0, List.append(hand_of(mid, 0), at(hand_of(mid, 1), 0))) })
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
    and Str.contains(run(m, ["help"]).last_msg, "solo")
    and Str.contains(run(m, ["help"]).last_msg, "restart")
    and run(m, ["as p3"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["go"]).last_msg == "ERROR: go_is_automatic"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and Str.starts_with(run(m, ["new 5"]).last_msg, "NEW match DEAL hand 1")
    and run(m, ["fly"]).last_msg == "ERROR: unknown_command fly"
}

# Seeds that reduce to 0 normalise to 1, so their snapshots restore.
expect {
    m = run(init(42), ["new 1000000007"])
    m.seed == 1
    and init(1000000007).seed == 1
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Aliases are canonical: each alias lands on the identical model and
# snapshot as its logged command. Restart is its own command: it keeps
# the mode and level and deals the next seed.
expect {
    m = init(42)
    h = hand_of(m, 0)
    a = card_name(at(h, 0))
    b = card_name(at(h, 1))
    peg = lay_away(m)
    lead = card_name(List.first(legal_cards(peg, peg.turn)) ?? 52)
    snapshot(run(m, ["d ${a} ${b}"])) == snapshot(run(m, ["discard ${a} ${b}"]))
    and snapshot(run(peg, ["as p2", "p ${lead}"])) == snapshot(run(peg, ["as p2", "play ${lead}"]))
    and run(m, ["restart"]).seed == normalize_seed(m.seed + 1)
    and run(m, ["restart"]).viewer == m.viewer
    and run(m, ["restart"]).level == m.level
    and snapshot(run(m, ["again"])) == snapshot(run(m, ["restart"]))
    and snapshot(run(m, ["cpu"])) == snapshot(run(m, ["solo"]))
    and snapshot(run(m, ["hotseat"])) == snapshot(run(m, ["duo"]))
    and snapshot(run(m, ["h"])) == snapshot(run(m, ["help"]))
}

# Solo: the CPU lays away at once (hidden), the human keeps six cards,
# no CPU card leaks into the projection, and the snapshot round-trips
# with the mode carried in the unchanged viewer field.
expect {
    m = run(init(42), ["solo"])
    text = Str.join_with(projection(m, "solo"), "\n")
    m.viewer == "solo"
    and m.phase == "discard"
    and List.len(hand_of(m, 0)) == 6
    and List.len(list_at(m.kept, 1)) == 4
    and List.len(m.crib) == 2
    and Str.contains(m.last_msg, "CPU p2 lays away two (hidden)")
    and Str.contains(m.last_msg, "your move: discard two cards")
    and Str.contains(text, "your hand: ${deck_text(hand_of(m, 0))}")
    and List.all(list_at(m.dealt, 1), |c| !(Str.contains(text, card_name(c))))
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Guidance and buttons: the goal race, a discard tip naming the crib
# owner, pegging previews with points, and [Label] buttons in the view
# that are exactly the canonical commands.
expect {
    m = init(42)
    text = Str.join_with(projection(m, "p1"), "\n")
    peg = { ..lay_away(m), hands: [test_cards("2H"), test_cards("KD 3S")], count: 5, sequence: [{ seat: 0, card: parse_card("5C") }], turn: 1, scores: [101, 80] }
    peg_text = Str.join_with(projection(peg, "p2"), "\n")
    Str.contains(text, "GOAL: first to 121")
    and Str.contains(text, "p1 needs 121, p2 needs 121")
    and Str.contains(text, "tip: discard ")
    and Str.contains(text, "the crib is yours: feed it")
    and Str.contains(view(m), "[discard ")
    and Str.contains(view(m), "[solo]")
    and Str.contains(peg_text, "KD to 15 (+2 fifteen)")
    and Str.contains(peg_text, "p1 needs 20, p2 needs 41")
    and Str.contains(peg_text, "closing stretch")
    and Str.contains(buttons_line({ ..peg, viewer: "p2" }), "[play KD]")
}

# CPU choices: it takes fifteen when offered, and the discard evaluator
# keeps the three fives and the jack rather than breaking them up.
expect {
    base = lay_away(init(42))
    peg = { ..base, viewer: "solo", hands: [test_cards("2H 9C"), test_cards("KD 2C")], count: 5, sequence: [{ seat: 0, card: parse_card("5C") }], turn: 1, scores: [0, 0] }
    rich = { ..init(42), hands: [test_cards("5C 5D 5S JH 2C 9D"), hand_of(init(42), 1)] }
    best = best_discard(rich, 0)
    cpu_card(peg) == parse_card("KD")
    and ((best.a == parse_card("2C") and best.b == parse_card("9D")) or (best.a == parse_card("9D") and best.b == parse_card("2C")))
}

# A whole solo match reaches a terminal outcome through the public
# commands alone, its snapshot replays unchanged, the view offers the
# restart buttons, and restart deals a fresh solo match.
expect {
    done = solo_auto(run(init(42), ["solo"]), 200)
    fresh = run(done, ["restart"])
    done.phase == "over"
    and done.winner < 2
    and at(done.scores, done.winner) >= 121
    and Str.contains(done.last_msg, "OVER")
    and snapshot(restore(snapshot(done))) == snapshot(done)
    and Str.contains(view(done), "[restart]")
    and fresh.phase == "discard"
    and fresh.hand_no == 1
    and fresh.scores == [0, 0]
    and fresh.viewer == "solo"
    and fresh.seed == normalize_seed(done.seed + 1)
    and fresh.level == (if done.winner == 0 { done.level + 1 } else { done.level })
    and List.len(fresh.crib) == 2
}

# Extra arguments never act, and a refused command changes nothing but
# the notice: no card moves, no seed changes, no step is counted.
# There is no undo or hint command to refund or reveal anything.
expect {
    m = init(42)
    h = hand_of(m, 0)
    a = card_name(at(h, 0))
    b = card_name(at(h, 1))
    peg = lay_away(m)
    lead = card_name(List.first(legal_cards(peg, peg.turn)) ?? 52)
    junk = run(m, ["discard ${a} ${b} junk"])
    junk.last_msg == "ERROR: extra_arguments discard"
    and junk.hands == m.hands
    and junk.crib == m.crib
    and junk.steps == m.steps
    and run(peg, ["as p2", "play ${lead} junk"]).last_msg == "ERROR: extra_arguments play"
    and run(m, ["restart 999"]).last_msg == "ERROR: extra_arguments restart"
    and run(m, ["restart 999"]).seed == m.seed
    and run(m, ["solo junk"]).last_msg == "ERROR: extra_arguments solo"
    and run(m, ["help junk"]).last_msg == "ERROR: extra_arguments help"
    and run(m, ["as p1 junk"]).last_msg == "ERROR: extra_arguments as"
    and run(m, ["undo"]).last_msg == "ERROR: unknown_command undo"
    and run(m, ["hint"]).last_msg == "ERROR: unknown_command hint"
    and run(m, ["discard ${a} ${a}"]).steps == m.steps
}

# Solo locks the viewer: the CPU hand cannot be inspected or taken
# over mid-match, and the refusal changes nothing. In duo the viewer
# names accept either case.
expect {
    m = run(init(42), ["solo"])
    peek = run(m, ["as p2"])
    peek.last_msg == "ERROR: solo_viewer_locked"
    and peek.viewer == "solo"
    and peek.hands == m.hands
    and peek.steps == m.steps
    and run(m, ["as spectator"]).last_msg == "ERROR: solo_viewer_locked"
    and run(init(42), ["as P2"]).viewer == "p2"
    and run(init(42), ["as SPECTATOR"]).viewer == "spectator"
}

# Switching mode or restarting never redeals a seen deck: the seed
# advances, the mode and level are the setup that is preserved.
expect {
    duo = init(42)
    solo = run(duo, ["solo"])
    back = run(solo, ["duo"])
    solo.seed == normalize_seed(duo.seed + 1)
    and solo.level == duo.level
    and back.seed == normalize_seed(solo.seed + 1)
    and back.viewer == "p1"
    and run(solo, ["restart"]).seed == normalize_seed(solo.seed + 1)
    and run(solo, ["restart"]).viewer == "solo"
    and run(solo, ["new 42"]).seed == 42
    and run(solo, ["new 42"]).viewer == "solo"
}

# Every grade is reachable, and the goal line warns when a seat is
# within ten of winning and names the CPU level in solo.
expect {
    danger = { ..lay_away(init(42)), viewer: "solo", level: 3, scores: [80, 115] }
    grade_of([121, 90], 0) == "S"
    and grade_of([121, 91], 0) == "A"
    and grade_of([121, 101], 0) == "B"
    and grade_of([121, 111], 0) == "C"
    and grade_of([111, 121], 1) == "D"
    and grade_of([91, 121], 1) == "E"
    and grade_of([90, 121], 1) == "F"
    and Str.contains(goal_line(danger), "DANGER: p2 is within 6 of winning")
    and Str.contains(goal_line(danger), "CPU level 3")
}

# Forged snapshots outside the reachable bounds are refused, a legacy
# snapshot without the additive level restores at level 1, and a solo
# snapshot with the CPU to move is driven on restore so its buttons
# are never a dead end.
expect {
    m = init(42)
    peg = lay_away(m)
    legacy = RocJson.encode_or(RocJson.Object([
        { key: "v", value: RocJson.String("CRIBBAGE1") },
        { key: "seed", value: num(m.seed) },
        { key: "hand_no", value: num(m.hand_no) },
        { key: "kept", value: cards_json(m.kept) },
        { key: "hands", value: cards_json(m.hands) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "turn", value: num(m.turn) },
        { key: "sequence", value: RocJson.String("") },
        { key: "pegged", value: RocJson.String("") },
        { key: "last_player", value: num(m.last_player) },
        { key: "scores", value: RocJson.Array(List.map(m.scores, num)) },
        { key: "winner", value: num(m.winner) },
        { key: "viewer", value: RocJson.String(m.viewer) },
        { key: "journal", value: RocJson.from_strings(m.journal) },
        { key: "steps", value: num(m.steps) },
        { key: "last_msg", value: RocJson.String(m.last_msg) },
    ]), "{}")
    restored = restore(legacy)
    waiting = restore(snapshot({ ..peg, viewer: "solo" }))
    restored.level == 1
    and restored.seed == m.seed
    and restored.hands == m.hands
    and snapshot(restore(snapshot({ ..peg, phase: "over", winner: 1, scores: [80, 999] }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..peg, phase: "over", winner: 1, scores: [121, 121] }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..peg, phase: "discard" }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, scores: [120, 0] }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, level: 99 }))) == snapshot({ ..m, level: 5 })
    and (waiting.phase == "over" or waiting.turn == 0)
    and Str.contains(buttons_line(waiting), "[quit]")
}

# Seeds deal different decks, the next hand is a fresh shuffle, and
# seed 0 is the legacy seed 1.
expect {
    init(1).deck != init(2).deck
    and init(2).deck != init(3).deck
    and shuffled(42, 1) != shuffled(42, 2)
    and init(0).seed == 1
    and snapshot(init(0)) == snapshot(init(1))
}

# Button-only play both wins and loses: pressing only the suggested
# discard button and a legal play button, strong pegging takes a
# match and weak pegging drops one, each ending graded.
expect {
    found = List.fold(RocList.indices(16), { win: Bool.False, lose: Bool.False }, |acc, i| {
        strong = if acc.win { acc } else {
            done = button_auto(run(init(i + 1), ["solo"]), 200, Bool.True)
            { win: done.phase == "over" and done.winner == 0 and List.any(["S", "A", "B", "C"], |g| g == grade_of(done.scores, done.winner)), lose: acc.lose }
        }
        if strong.lose { strong } else {
            done = button_auto(run(init(i + 1), ["solo"]), 200, Bool.False)
            { win: strong.win, lose: done.phase == "over" and done.winner == 1 and List.any(["D", "E", "F"], |g| g == grade_of(done.scores, done.winner)) }
        }
    })
    found.win and found.lose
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
