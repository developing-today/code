import lib.Ui
import lib.Line
import lib.RocJson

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
##   only as card counts, and records carry no hidden card.
## - The deal publishes the SHA-256 of the shuffled deck. When the hand ends
##   the journal reveals the deck and every original hand, and checks the
##   deck against the commitment.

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
    start = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 11) }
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
commitment = |hand_no, cards| sha256_hex(Str.to_utf8("spades hand ${U64.to_str(hand_no)} deck ${deck_text(cards)}"))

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
    hands = List.map(seq(4), |s| sort_cards(List.map(List.keep_if(seq(52), |k| (first + k) % 4 == s), |k| List.get(deck, k) ?? 0)))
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
        tricks: 0,
        broken: Bool.False,
        won: [0, 0, 0, 0],
    }
    logged = log(base, "hand ${U64.to_str(hand_no)} dealt by ${seat_name(dealer_of(hand_no))}, deck commitment ${commit}")
    { ..logged, last_msg: "DEAL hand ${U64.to_str(hand_no)} dealer ${seat_name(dealer_of(hand_no))} BID ${seat_name(first)}" }
}

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "bid" => handle_bid(model, arg(cmd.args, 0))
        "play" => handle_play(model, arg(cmd.args, 0))
        "new" => handle_new(model, cmd.args)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE spades" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as n|e|s|w|spectator | bid 1-13|nil | play <card> | new <seed> [target] | quit. Cards are rank then suit: 2C, 10D or TD, QS, AH"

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
    } else if target < 10 or target > 2000 {
        { ..model, last_msg: "ERROR: invalid_target" }
    } else {
        fresh = new_match(seed % 1000000007, target, model.viewer)
        { ..fresh, last_msg: "NEW match target=${U64.to_str(target)} ${fresh.last_msg}" }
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
        n = parse_u64_or(text, no_bid)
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
        { ..model, last_msg: "ERROR: spectator_cannot_act" }
    } else if model.phase != "bid" {
        { ..model, last_msg: "ERROR: not_bidding" }
    } else if seat != model.turn {
        { ..model, last_msg: "ERROR: not_your_turn ${seat_name(model.turn)}" }
    } else if bid == no_bid {
        { ..model, last_msg: "ERROR: invalid_bid" }
    } else {
        bids = put_at(model.bids, seat, bid)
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
    if !holds(hand, card) {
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

handle_play : Model, Str -> Model
handle_play = |model, text| {
    card = parse_card(text)
    seat = acting_seat(model)
    if seat >= 4 {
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
                hands: put_at(model.hands, seat, List.keep_if(hand_of(model, seat), |c| c != card)),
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
    won = put_at(model.won, winner, at(model.won, winner) + 1)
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
    contract_points = (10 * contract).to_i64_wrap()
    base = if contract == 0 { contract_points } else if made >= contract { contract_points + over.to_i64_wrap() } else { 0 - contract_points }
    nil_points = List.fold(nils, base, |acc, s| if at(won, s) == 0 { acc + 100 } else { acc - 100 })
    bags = bags_before + over + nil_tricks
    penalty = bags >= 10
    contract_note = if contract == 0 { "no contract" } else if made >= contract { "made ${U64.to_str(made)}/${U64.to_str(contract)}" } else { "set ${U64.to_str(made)}/${U64.to_str(contract)}" }
    nil_notes = List.map(nils, |s| if at(won, s) == 0 { ", ${seat_name(s)} nil made" } else { ", ${seat_name(s)} nil failed" })
    penalty_note = if penalty { ", 10 bags -100" } else { "" }
    {
        delta: if penalty { nil_points - 100 } else { nil_points },
        bags: if penalty { bags - 10 } else { bags },
        penalty: penalty,
        note: "${team_name(team)} ${contract_note}${Str.join_with(nil_notes, "")}${penalty_note}",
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
    dealt_lines = List.map(seq(4), |s| "hand ${hand} reveal ${seat_name(s)} dealt ${deck_text(list_at(model.dealt, s))}")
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
        over = log({ ..scored, phase: "over", winner: team }, "match over, ${team_name(team)} won")
        { ..over, last_msg: "OVER ${team_name(team)} won ${score_text} commitment ${check}" }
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

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    counts = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")
    bids = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${bid_word(at(model.bids, s))}"), " ")
    won = Str.join_with(List.map(seq(4), |s| "${seat_name(s)}=${U64.to_str(at(model.won, s))}"), " ")
    trick = if List.is_empty(model.trick) { "(empty)" } else { Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ") }
    last = if List.is_empty(model.last_trick) {
        []
    } else {
        ["last trick: ${Str.join_with(List.map(model.last_trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")} -> ${seat_name(model.last_winner)}"]
    }
    public = List.concat(["scores: ${scores_text(model.scores, model.bags)}", "bids: ${bids}", "tricks won: ${won}", "cards held: ${counts}", "trick: ${trick}"], last)
    if idx >= 4 {
        public
    } else {
        hand = hand_of(model, idx)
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
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Spades", [
            Ui.heading(1, "Spades as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("spades", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Spades", root, [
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

## Records carry only public facts: counts, bids, tricks, scores, the open
## trick, the commitment and the journal, whose reveals come after the hand
## ends.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("spades") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "hand", value: num(model.hand_no) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "commitment", value: RocJson.String(model.commit) },
    { key: "cards_held", value: RocJson.Array(List.map(seq(4), |s| num(List.len(hand_of(model, s))))) },
    { key: "bids", value: RocJson.Array(List.map(model.bids, |b| RocJson.String(bid_word(b)))) },
    { key: "tricks_won", value: RocJson.Array(List.map(model.won, num)) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, |s| RocJson.Number(I64.to_str(s)))) },
    { key: "bags", value: RocJson.Array(List.map(model.bags, num)) },
    { key: "trick", value: RocJson.String(Str.join_with(List.map(model.trick, |p| "${seat_name(p.seat)} ${card_name(p.card)}"), ", ")) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("spades") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(team_names, |t| RocJson.String(t))) },
            { key: "outcome", value: RocJson.String(if model.phase == "over" { team_name(model.winner) } else { "in_progress" }) },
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
        if json_str_or(obj, "v", "") != "SPADES1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            target = json_u64_or(obj, "target", default_target)
            hand_no = json_u64_or(obj, "hand_no", 0)
            phase = json_str_or(obj, "phase", "")
            viewer = json_str_or(obj, "viewer", "n")
            if seed == 0 or seed >= 1000000007 or hand_no == 0 or hand_no > 1000 or target < 10 or target > 2000 or !List.any(["bid", "play", "over"], |p| p == phase) {
                init(0)
            } else {
                dealt = deal({ ..new_match(seed, target, "n"), hand_no: hand_no - 1 })
                hands = List.map(json_array(obj, "hands"), |v| parse_cards(json_as_str(v)))
                bids = List.map(json_array(obj, "bids"), |v| json_num_or(v, no_bid))
                trick = parse_plays(json_str_or(obj, "trick", ""))
                last_trick = parse_plays(json_str_or(obj, "last_trick", ""))
                won = List.map(json_array(obj, "won"), |v| json_num(v))
                scores = List.map(json_array(obj, "scores"), |v| parse_i64(json_as_str(v)))
                bags = List.map(json_array(obj, "bags"), |v| json_num(v))
                tricks = json_u64_or(obj, "tricks", 0)
                held = List.fold(hands, List.map(trick, |p| p.card), |acc, h| List.concat(acc, h))
                shape_ok = List.len(hands) == 4 and List.len(bids) == 4 and List.len(won) == 4 and List.len(scores) == 2 and List.len(bags) == 2 and tricks <= 13
                cards_ok = List.all(held, |c| c < 52) and distinct(held) == List.len(held) and List.len(held) == 52 - tricks * 4
                bids_ok = List.all(bids, |b| b <= 13 or b == no_bid) and (phase == "bid" or List.all(bids, |b| b != no_bid))
                counts_ok = List.fold(won, 0, |acc, w| acc + w) == tricks and List.all(bags, |b| b < 10)
                if !shape_ok or !cards_ok or !bids_ok or !counts_ok {
                    init(0)
                } else {
                    {
                        ..dealt,
                        hands: List.map(hands, sort_cards),
                        bids: bids,
                        phase: phase,
                        turn: json_u64_or(obj, "turn", 0) % 4,
                        trick: trick,
                        last_trick: last_trick,
                        last_winner: json_u64_or(obj, "last_winner", 0) % 4,
                        tricks: tricks,
                        broken: json_bool_or(obj, "broken", Bool.False),
                        won: won,
                        scores: scores,
                        bags: bags,
                        winner: if json_u64_or(obj, "winner", 2) < 2 { json_u64_or(obj, "winner", 2) } else { 2 },
                        viewer: if List.any(seat_names, |n| n == viewer) or viewer == "spectator" { viewer } else { "n" },
                        journal: List.take_last(List.map(json_array(obj, "journal"), |v| Line.format_line(json_as_str(v))), max_journal),
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY spades")),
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

## `-40` or `120`; 0 when it is not a number.
parse_i64 : Str -> I64
parse_i64 = |text| {
    bytes = Str.to_utf8(text)
    if (List.first(bytes) ?? 0) == 45 {
        0 - parse_u64_or(bytes_to_str(List.drop_first(bytes, 1)), 0).to_i64_wrap()
    } else {
        parse_u64_or(text, 0).to_i64_wrap()
    }
}

json_num_or : RocJson, U64 -> U64
json_num_or = |v, fallback| match RocJson.as_number(v) {
    Ok(s) => parse_u64_or(s, fallback)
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

## Every seat bids the same number in turn.
bid_all : Model, Str -> Model
bid_all = |model, word| List.fold(seq(4), model, |m, _| run(m, ["as ${seat_name(m.turn)}", "bid ${word}"]))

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

# Cards: names round-trip, 10 and T both read, junk is refused.
expect List.all(seq(52), |c| parse_card(card_name(c)) == c)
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
    m1.last_msg == "ERROR: not_your_turn e"
    and m2.last_msg == "ERROR: invalid_bid"
    and m3.last_msg == "ERROR: spectator_cannot_act"
    and m4.phase == "play"
    and m4.bids == [3, 4, 0, 2]
    and m4.turn == 1
    and Str.contains(m4.last_msg, "PLAY e leads")
    and Str.contains(Str.join_with(projection(m4, "spectator"), "\n"), "bids: n=3 e=4 s=nil w=2")
    and run(m4, ["as n", "bid 5"]).last_msg == "ERROR: not_bidding"
}

# Spades cannot be led before one is played, unless the leader holds only
# spades; a seat that can follow suit must.
expect {
    base = bid_all(init(7), "3")
    hand = [parse_card("3S"), parse_card("5C")]
    m = { ..base, hands: put_at(base.hands, 0, hand), trick: [], turn: 0, viewer: "n" }
    only_spades = { ..m, hands: put_at(base.hands, 0, [parse_card("3S")]) }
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
# tampered snapshot with a duplicated card is refused.
expect {
    m0 = autoplay(bid_all(init(11), "2"), 6)
    m = { ..m0, scores: [-40, 120], bags: [3, 0] }
    back = restore(snapshot(m))
    bad = snapshot({ ..m, hands: put_at(m.hands, 0, List.append(hand_of(m, 0), List.first(hand_of(m, 1)) ?? 0)) })
    snapshot(back) == snapshot(m)
    and back.scores == [-40, 120]
    and snapshot(restore(bad)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
}
