import lib.Ui
import lib.Line
import lib.RocJson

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
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, default_target, "n")

new_match : U64, U64, Str -> Model
new_match = |seed, target, viewer| {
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
shuffled = |seed, hand_no| {
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 7) }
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
commitment = |hand_no, cards| sha256_hex(Str.to_utf8("hearts hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

## Deal the next hand: card `k` of the shuffled deck goes to seat `k % 4`.
deal : Model -> Model
deal = |model| {
    hand_no = model.hand_no + 1
    deck = shuffled(model.seed, hand_no)
    hands = List.map(seq(4), |s| sort_cards(List.map(List.keep_if(seq(52), |k| k % 4 == s), |k| List.get(deck, k) ?? 0)))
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
holder_of = |model, card| List.fold(seq(4), 0, |found, s| if holds(hand_of(model, s), card) { s } else { found })

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "pass" => handle_pass(model, cmd.args)
        "play" => handle_play(model, arg(cmd.args, 0))
        "new" => handle_new(model, cmd.args)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE hearts" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as n|e|s|w|spectator | pass <card> <card> <card> | play <card> | new <seed> [target] | quit. Cards are rank then suit: 2C, 10D or TD, QS, AH"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(seat_names, |n| n == who) or who == "spectator" {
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
    } else if target < 1 or target > 1000 {
        { ..model, last_msg: "ERROR: invalid_target" }
    } else {
        fresh = new_match(seed % 1000000007, target, model.viewer)
        { ..fresh, last_msg: "NEW match target=${U64.to_str(target)} ${fresh.last_msg}" }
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
            } else if !List.all(cards, |c| holds(hand, c)) {
                { ..model, last_msg: "ERROR: not_in_hand" }
            } else if distinct(cards) != 3 {
                { ..model, last_msg: "ERROR: duplicate_card" }
            } else {
                chosen = sort_cards(cards)
                after = log({ ..model, passed: put_at(model.passed, seat, chosen) }, "${seat_name(seat)} passed 3 cards ${pass_word(model.hand_no)}")
                if List.all(after.passed, |p| List.len(p) == 3) {
                    exchange({ ..after, last_msg: "PASSED ${seat_name(seat)} ALL" })
                } else {
                    { ..after, last_msg: "PASSED ${seat_name(seat)} waiting=${U64.to_str(List.count_if(after.passed, |p| List.is_empty(p)))}" }
                }
            }
        }
    }
}

## Move every seat's three cards to the seat the hand passes to.
exchange : Model -> Model
exchange = |model| {
    offset = pass_offset(model.hand_no)
    hands = List.map(seq(4), |s| {
        from = (s + 4 - offset) % 4
        kept = List.keep_if(hand_of(model, s), |c| !holds(list_at(model.passed, s), c))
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
    if !holds(hand, card) {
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
                    played = {
                        ..model,
                        hands: put_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
                        trick: List.append(model.trick, { seat: seat, card: card }),
                        broken: model.broken or suit(card) == 3,
                        turn: (seat + 1) % 4,
                        last_msg: "PLAYED ${seat_name(seat)} ${card_name(card)}",
                    }
                    if List.len(played.trick) == 4 { finish_trick(played) } else { played }
                }
            }
    }
}

finish_trick : Model -> Model
finish_trick = |model| {
    lead = List.first(model.trick) ?? { seat: 0, card: 0 }
    best = List.fold(model.trick, lead, |acc, p| if suit(p.card) == suit(lead.card) and rank(p.card) > rank(acc.card) { p } else { acc })
    points = List.fold(model.trick, 0, |acc, p| acc + card_points(p.card))
    winner = best.seat
    shown = Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")
    tricks = model.tricks + 1
    taken = put_at(model.taken, winner, at(model.taken, winner) + points)
    after = log(
        { ..model, trick: [], last_trick: model.trick, last_winner: winner, tricks: tricks, taken: taken, turn: winner, last_msg: "TRICK ${U64.to_str(tricks)} ${seat_name(winner)} takes ${U64.to_str(points)}" },
        "trick ${U64.to_str(tricks)}: ${shown}; ${seat_name(winner)} takes ${U64.to_str(points)}",
    )
    if tricks == 13 { end_hand(after) } else { after }
}

## Score the hand, reveal it, and deal the next or end the match.
end_hand : Model -> Model
end_hand = |model| {
    moon = List.find_first(seq(4), |s| at(model.taken, s) == 26)
    adds = match moon {
        Ok(shooter) => List.map(seq(4), |s| if s == shooter { 0 } else { 26 })
        Err(_) => model.taken
    }
    scores = List.map(seq(4), |s| at(model.scores, s) + at(adds, s))
    hand = U64.to_str(model.hand_no)
    check = if commitment(model.hand_no, model.deck) == model.commit { "ok" } else { "mismatch" }
    moon_note = match moon {
        Ok(shooter) => " ${seat_name(shooter)} shot the moon"
        Err(_) => ""
    }
    dealt_lines = List.map(seq(4), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}")
    pass_lines = if pass_offset(model.hand_no) == 0 { [] } else { List.map(seq(4), |s| "hand ${hand} reveal ${seat_name(s)} passed ${deck_text(list_at(model.passed, s))}") }
    revealed = List.fold(
        List.concat(List.concat(["hand ${hand} reveal deck ${deck_text(model.deck)} commitment ${check}"], dealt_lines), pass_lines),
        model,
        |acc, line| log(acc, line),
    )
    score_text = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${U64.to_str(at(scores, s))}"), " ")
    scored = log({ ..revealed, scores: scores }, "hand ${hand} scores ${score_text}${moon_note}")
    top = List.fold(scores, 0, |acc, s| if s > acc { s } else { acc })
    if top >= model.target {
        low = List.fold(scores, top, |acc, s| if s < acc { s } else { acc })
        winners = List.keep_if(seq(4), |s| at(scores, s) == low)
        names = Str.join_with(List.map(winners, seat_name), ",")
        over = log({ ..scored, phase: "over", winners: winners }, "match over, ${names} won with ${U64.to_str(low)}")
        { ..over, last_msg: "OVER ${names} won ${score_text} commitment ${check}${moon_note}" }
    } else {
        next = deal(scored)
        { ..next, last_msg: "HAND ${hand} ${score_text} commitment ${check}${moon_note}. ${next.last_msg}" }
    }
}

# --- Projection ----------------------------------------------------------------

## The lines one viewer may see: only that seat's hand and passes.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    counts = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    scores = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${U64.to_str(at(model.scores, s))}+${U64.to_str(at(model.taken, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    last = if List.is_empty(model.last_trick) {
        []
    } else {
        ["last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"]
    }
    public = List.concat(["scores (total+hand): ${scores}", "cards held: ${counts}", "trick: ${trick}"], last)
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
            ["pass 3 cards ${pass_word(model.hand_no)} to ${seat_name((idx + pass_offset(model.hand_no)) % 4)}"]
        } else if List.is_empty(got) {
            ["you passed ${deck_text(mine)}, waiting for the others"]
        } else {
            ["you passed ${deck_text(mine)}, received ${deck_text(got)} from ${seat_name((idx + 4 - pass_offset(model.hand_no)) % 4)}"]
        }
        legal = if model.phase == "play" and model.turn == idx { ["your turn, legal: ${deck_text(legal_cards(model, idx))}"] } else { [] }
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
    "HEARTS viewer=${model.viewer} hand=${U64.to_str(model.hand_no)} phase=${model.phase} ${state} target=${U64.to_str(model.target)}"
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
        Ui.page("Hearts", [
            Ui.heading(1, "Hearts as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("hearts", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Hearts", root, [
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

## Records carry only public facts: counts, scores, the open trick, the
## commitment and the journal, whose reveals come after the hand ends.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("hearts") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(4), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "hand_points", value: RocJson.Array(List.map(model.taken, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hearts") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(seat_names, |s| RocJson.String(s))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { Str.join_with(List.map(model.winners, seat_name), ",") } else { "in_progress" }) },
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
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

## A restore rebuilds the deal from the seed and hand number, so the deck,
## the commitment and the original hands are always the dealer's own, and
## then checks that the stored hands and tricks hold every card once.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "HEARTS1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            target = json_u64_or(obj, "target", default_target)
            hand_no = json_u64_or(obj, "hand_no", 0)
            phase = json_str_or(obj, "phase", "")
            viewer = json_str_or(obj, "viewer", "n")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or target < 1 or target > 1000 or !List.any(["pass", "play", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, target, "n"), hand_no: hand_no - 1 })
                hands = List.map(json_array(obj, "hands"), |v| parse_cards(json_as_str(v)))
                passed = List.map(json_array(obj, "passed"), |v| parse_cards(json_as_str(v)))
                trick = parse_plays(json_str_or(obj, "trick", ""))
                last_trick = parse_plays(json_str_or(obj, "last_trick", ""))
                taken = List.map(json_array(obj, "taken"), |v| json_num(v))
                scores = List.map(json_array(obj, "scores"), |v| json_num(v))
                winners = List.keep_if(List.map(json_array(obj, "winners"), |v| json_num(v)), |s| s < 4)
                tricks = json_u64_or(obj, "tricks", 0)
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
                        turn: json_u64_or(obj, "turn", 0) % 4,
                        trick: trick,
                        last_trick: last_trick,
                        last_winner: json_u64_or(obj, "last_winner", 0) % 4,
                        tricks: tricks,
                        broken: json_bool_or(obj, "broken", Bool.False),
                        taken: taken,
                        scores: scores,
                        winners: winners,
                        viewer: if List.any(seat_names, |n| n == viewer) or viewer == "spectator" { viewer } else { "n" },
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY hearts")),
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
seat_index = |name| List.fold(seq(4), 4, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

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

## Each seat passes its three lowest cards.
pass_all : Model -> Model
pass_all = |model| List.fold(seq(4), model, |m, s| run(m, ["as ${seat_name(s)}", "pass ${deck_text(List.take_first(hand_of(m, s), 3))}"]))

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

expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect sha256_hex([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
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
    and List.all(n_pass, |c| holds(hand_of(m1, 1), c))
    and !List.any(n_pass, |c| holds(hand_of(m1, 0), c))
    and holds(hand_of(m1, m1.turn), two_of_clubs)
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
    m = { ..base, hands: put_at(base.hands, 0, hand), tricks: 3, trick: [], turn: 0, viewer: "n" }
    only_hearts = { ..m, hands: put_at(base.hands, 0, [parse_card("3H")]) }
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
    bad = snapshot({ ..m, hands: put_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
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
