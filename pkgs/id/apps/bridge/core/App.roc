import lib.Ui
import lib.Line
import lib.RocJson
import cards.Cards
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import primitives.Cohort
import hidden.HiddenView

## Bridge deal foundation for the hidden-information starter suite (#21455).
## A seed and hand number determine one 52-card deal; views reveal a hand only
## to its owner, while the public record contains counts and a commitment.

Model : {
    seed : U64,
    hand_no : U64,
    deck : List(U64),
    hands : List(List(U64)),
    dealt : List(List(U64)),
    commitment : Str,
    viewer : Str,
    auction_calls : List(Str),
    auction_turn : U64,
    highest_contract : U64,
    highest_bidder : U64,
    doubled : U64,
    consecutive_passes : U64,
    auction_closed : Bool,
    declarer : U64,
    play_turn : U64,
    trick_leader : U64,
    trick_cards : List(U64),
    trick_players : List(U64),
    played_cards : List(U64),
    played_players : List(U64),
    tricks_taken : List(U64),
    dummy_visible : Bool,
    play_calls : List(Str),
    cpu : Bool,
    score_ns : U64,
    score_ew : U64,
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
    program = { init, update, view: action_view, layout, records, wants, snapshot, restore }
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init, update: |m, line| update(m, 1, line), view }
}

seat_names : List(Str)
seat_names = ["n", "e", "s", "w"]

help_text : Str
help_text = "COMMANDS: as n|e|s|w|spectator | bid <1C..7NT|pass|double|redouble> | play <card> | hint | cpu | next | new <seed> | help | quit"

init : U64 -> Model
init = |seed| deal({
    seed: if seed == 0 { 1 } else { seed % 1000000007 },
    hand_no: 0,
    deck: [],
    hands: [[], [], [], []],
    dealt: [[], [], [], []],
    commitment: "",
    viewer: "n",
    auction_calls: [],
    auction_turn: 0,
    highest_contract: 0,
    highest_bidder: 4,
    doubled: 0,
    consecutive_passes: 0,
    auction_closed: Bool.False,
    declarer: 4,
    play_turn: 0,
    trick_leader: 0,
    trick_cards: [],
    trick_players: [],
    played_cards: [],
    played_players: [],
    tricks_taken: [0, 0, 0, 0],
    dummy_visible: Bool.False,
    play_calls: [],
    cpu: Bool.False,
    score_ns: 0,
    score_ew: 0,
    last_msg: "",
    difficulty: "normal",
})

## Dealing the next hand preserves seed, viewer, cpu mode and the cumulative
## duplicate scores through the record spread; only per-hand state resets.
deal : Model -> Model
deal = |m| {
    hand_no = m.hand_no + 1
    deck = shuffled(m.seed, hand_no)
    hands = Cards.deal_round(deck, 4)
    commit = Blake3.hash_bytes(Str.to_utf8("bridge hand ${U64.to_str(hand_no)} ${cards_text(deck)}"))
    {
        ..m,
        hand_no,
        deck,
        hands,
        dealt: hands,
        commitment: commit,
        auction_calls: [],
        auction_turn: (hand_no + 3) % 4,
        highest_contract: 0,
        highest_bidder: 4,
        doubled: 0,
        consecutive_passes: 0,
        auction_closed: Bool.False,
        declarer: 4,
        play_turn: 0,
        trick_leader: 0,
        trick_cards: [],
        trick_players: [],
        played_cards: [],
        played_players: [],
        tricks_taken: [0, 0, 0, 0],
        dummy_visible: Bool.False,
        play_calls: [],
        last_msg: "DEALT hand ${U64.to_str(hand_no)}; dealer ${seat_name((hand_no + 3) % 4)}; 13 cards per seat; commitment ${commit}",
    }
}

## The 52 cards in the seeded order for one hand: the shared draw-without-
## replacement deal from a seed and hand mix that is Bridge's own.
shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| Cards.draw_shuffle(Rng.step(seed * 2654435761 + hand_no * 40503 + 11)).deck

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
id_cohort_base_update = |m, _pid, raw| {
    cmd = Line.parse_line(raw)
    match cmd.command {
        "" => m
        "as" => {
            who = List.first(cmd.args) ?? ""
            if List.any(seat_names, |s| s == who) or who == "spectator" {
                { ..m, viewer: who, last_msg: "VIEWER ${who}" }
            } else { { ..m, last_msg: "ERROR: invalid_viewer" } }
        }
        "new" => {
            value = parse_u64(List.first(cmd.args) ?? "0")
            if value == 0 { { ..m, last_msg: "ERROR: invalid_seed" } }
            else { cpu_loop(deal({ ..m, seed: value % 1000000007, hand_no: 0, score_ns: 0, score_ew: 0 })) }
        }
        "bid" => after_action(handle_bid(m, List.first(cmd.args) ?? ""))
        "play" => after_action(handle_play(m, List.first(cmd.args) ?? ""))
        "hint" => { ..m, last_msg: hint_text(m) }
        "cpu" => toggle_cpu(m)
        "next" => handle_next(m)
        "help" => { ..m, last_msg: help_text }
        "quit" => { ..m, last_msg: "BYE bridge" }
        _ => { ..m, last_msg: "ERROR: unknown_command" }
    }
}

contract_calls : List(Str)
contract_calls = [
    "1C", "1D", "1H", "1S", "1NT",
    "2C", "2D", "2H", "2S", "2NT",
    "3C", "3D", "3H", "3S", "3NT",
    "4C", "4D", "4H", "4S", "4NT",
    "5C", "5D", "5H", "5S", "5NT",
    "6C", "6D", "6H", "6S", "6NT",
    "7C", "7D", "7H", "7S", "7NT",
]

call_rank : Str -> U64
call_rank = |text| {
    if text == "pass" or text == "Pass" or text == "PASS" {
        0
    } else if text == "double" or text == "DOUBLE" or text == "X" {
        36
    } else if text == "redouble" or text == "REDOUBLE" or text == "XX" {
        37
    } else {
        find_call_rank(contract_calls, 1, text)
    }
}

find_call_rank : List(Str), U64, Str -> U64
find_call_rank = |calls, rank, wanted| match List.first(calls) {
    Err(_) => 99
    Ok(head) => if head == wanted { rank } else { find_call_rank(List.drop_first(calls, 1), rank + 1, wanted) }
}

call_text : U64 -> Str
call_text = |rank| {
    if rank == 0 { "Pass" }
    else if rank == 36 { "X" }
    else if rank == 37 { "XX" }
    else { List.get(contract_calls, rank - 1) ?? "?" }
}

seat_name : U64 -> Str
seat_name = |seat| List.get(seat_names, seat) ?? "?"

handle_bid : Model, Str -> Model
handle_bid = |m, raw_call| {
    seat = seat_index(m.viewer)
    rank = call_rank(raw_call)
    if m.auction_closed {
        { ..m, last_msg: "ERROR: auction_closed" }
    } else if seat >= 4 {
        { ..m, last_msg: "ERROR: spectator_cannot_bid" }
    } else if seat != m.auction_turn {
        { ..m, last_msg: "ERROR: not_your_turn ${seat_name(m.auction_turn)}" }
    } else if rank == 99 {
        { ..m, last_msg: "ERROR: invalid_call" }
    } else if rank == 0 {
        passes = m.consecutive_passes + 1
        closed = if m.highest_contract == 0 { passes >= 4 } else { passes >= 3 }
        next = {
            ..m,
            auction_calls: List.append(m.auction_calls, "Pass"),
            auction_turn: (seat + 1) % 4,
            consecutive_passes: passes,
            auction_closed: closed,
        }
        if closed {
            if m.highest_contract == 0 {
                { ..next, last_msg: "AUCTION CLOSED: PASSED OUT; type next for the next hand" }
            } else {
                start_play(next)
            }
        } else {
            { ..next, last_msg: "BID ${seat_name(seat)} Pass NEXT ${seat_name(next.auction_turn)}" }
        }
    } else if rank <= 35 {
        if rank <= m.highest_contract {
            { ..m, last_msg: "ERROR: bid_not_higher" }
        } else {
            next = {
                ..m,
                auction_calls: List.append(m.auction_calls, call_text(rank)),
                auction_turn: (seat + 1) % 4,
                highest_contract: rank,
                highest_bidder: seat,
                doubled: 0,
                consecutive_passes: 0,
            }
            { ..next, last_msg: "BID ${seat_name(seat)} ${call_text(rank)} NEXT ${seat_name(next.auction_turn)}" }
        }
    } else if rank == 36 {
        if m.highest_contract == 0 {
            { ..m, last_msg: "ERROR: double_without_contract" }
        } else if m.doubled != 0 {
            { ..m, last_msg: "ERROR: already_doubled" }
        } else if seat % 2 == m.highest_bidder % 2 {
            { ..m, last_msg: "ERROR: double_same_partnership" }
        } else {
            next = {
                ..m,
                auction_calls: List.append(m.auction_calls, "X"),
                auction_turn: (seat + 1) % 4,
                doubled: 1,
                consecutive_passes: 0,
            }
            { ..next, last_msg: "BID ${seat_name(seat)} X NEXT ${seat_name(next.auction_turn)}" }
        }
    } else if m.doubled != 1 or seat % 2 != m.highest_bidder % 2 {
        { ..m, last_msg: "ERROR: invalid_redouble" }
    } else {
        next = {
            ..m,
            auction_calls: List.append(m.auction_calls, "XX"),
            auction_turn: (seat + 1) % 4,
            doubled: 2,
            consecutive_passes: 0,
        }
        { ..next, last_msg: "BID ${seat_name(seat)} XX NEXT ${seat_name(next.auction_turn)}" }
    }
}

start_play : Model -> Model
start_play = |m| {
    declarer = first_declarer(m.auction_calls, 0, (m.hand_no + 3) % 4, m.highest_contract, m.highest_bidder % 2)
    leader = (declarer + 1) % 4
    { ..m, declarer, play_turn: leader, trick_leader: leader, last_msg: "AUCTION CLOSED: CONTRACT ${call_text(m.highest_contract)}${if m.doubled == 1 { " X" } else if m.doubled == 2 { " XX" } else { "" }}; declarer ${seat_name(declarer)}; opening lead ${seat_name(leader)}" }
}

first_declarer : List(Str), U64, U64, U64, U64 -> U64
first_declarer = |calls, i, dealer, contract, partnership| {
    if i >= List.len(calls) {
        4
    } else {
        rank = call_rank(List.get(calls, i) ?? "")
        seat = (dealer + i) % 4
        same_strain = rank > 0 and rank <= 35 and (rank - 1) % 5 == (contract - 1) % 5
        if same_strain and seat % 2 == partnership {
            seat
        } else {
            first_declarer(calls, i + 1, dealer, contract, partnership)
        }
    }
}

contract_level : U64 -> U64
contract_level = |contract| if contract == 0 { 0 } else { (contract - 1) / 5 + 1 }

contract_strain : U64 -> U64
contract_strain = |contract| if contract == 0 { 4 } else { (contract - 1) % 5 }

tricks_needed : U64 -> U64
tricks_needed = |contract| if contract == 0 { 0 } else { 6 + contract_level(contract) }

## Duplicate vulnerability rotates by hand number: hand 1 none, 2 NS,
## 3 EW, 4 both, then repeats.
vul_ns : U64 -> Bool
vul_ns = |hand_no| hand_no % 4 == 2 or hand_no % 4 == 0

vul_ew : U64 -> Bool
vul_ew = |hand_no| hand_no % 4 == 3 or hand_no % 4 == 0

vul_text : U64 -> Str
vul_text = |hand_no|
    if vul_ns(hand_no) and vul_ew(hand_no) { "both" }
    else if vul_ns(hand_no) { "NS" }
    else if vul_ew(hand_no) { "EW" }
    else { "none" }

declarer_vulnerable : Model -> Bool
declarer_vulnerable = |m| if m.declarer % 2 == 0 { vul_ns(m.hand_no) } else { vul_ew(m.hand_no) }

## Duplicate contract scoring. Points go to exactly one side: declarer's
## side when the contract makes, the defenders when it goes down. The
## cumulative totals therefore only ever grow.
contract_score : U64, U64, U64, Bool, Bool -> { ns : U64, ew : U64 }
contract_score = |contract, doubled, declarer_tricks, vulnerable, declarer_ns| {
    if contract == 0 or contract > 35 {
        { ns: 0, ew: 0 }
    } else {
        level = contract_level(contract)
        strain = contract_strain(contract)
        needed = tricks_needed(contract)
        if declarer_tricks >= needed {
            base = if strain < 2 { 20 * level } else if strain < 4 { 30 * level } else { 40 + 30 * (level - 1) }
            multiplier = if doubled == 1 { 2 } else if doubled == 2 { 4 } else { 1 }
            trick_score = base * multiplier
            game_bonus = if trick_score >= 100 { if vulnerable { 500 } else { 300 } } else { 50 }
            slam_bonus =
                if level == 6 { if vulnerable { 750 } else { 500 } }
                else if level == 7 { if vulnerable { 1500 } else { 1000 } }
                else { 0 }
            insult = if doubled == 1 { 50 } else if doubled == 2 { 100 } else { 0 }
            over_each =
                if doubled == 0 { if strain < 2 { 20 } else { 30 } }
                else if doubled == 1 { if vulnerable { 200 } else { 100 } }
                else if vulnerable { 400 } else { 200 }
            points = trick_score + game_bonus + slam_bonus + insult + (declarer_tricks - needed) * over_each
            if declarer_ns { { ns: points, ew: 0 } } else { { ns: 0, ew: points } }
        } else {
            under = needed - declarer_tricks
            doubled_penalty = if vulnerable { 200 + 300 * (under - 1) } else { 100 + 200 * (under - 1) }
            penalty =
                if doubled == 0 { under * (if vulnerable { 100 } else { 50 }) }
                else if doubled == 1 { doubled_penalty }
                else { 2 * doubled_penalty }
            if declarer_ns { { ns: 0, ew: penalty } } else { { ns: penalty, ew: 0 } }
        }
    }
}

handle_play : Model, Str -> Model
handle_play = |m, raw_card| {
    seat = seat_index(m.viewer)
    table_seat = m.play_turn
    dummy_seat = (m.declarer + 2) % 4
    controlled_seat = turn_actor(m, table_seat)
    hand_owner = if m.dummy_visible and table_seat == dummy_seat { dummy_seat } else { table_seat }
    card = parse_card(raw_card)
    hand = List.get(m.hands, hand_owner) ?? []
    lead_suit = if List.len(m.trick_cards) == 0 { 99 } else { (List.get(m.trick_cards, 0) ?? 0) / 13 }
    has_suit = List.any(hand, |c| c / 13 == lead_suit)
    if List.len(m.played_cards) >= 52 {
        { ..m, last_msg: "ERROR: hand_complete" }
    } else if !m.auction_closed or m.highest_contract == 0 {
        { ..m, last_msg: "ERROR: no_contract" }
    } else if seat >= 4 {
        { ..m, last_msg: "ERROR: spectator_cannot_play" }
    } else if seat != controlled_seat {
        { ..m, last_msg: "ERROR: not_your_turn ${seat_name(controlled_seat)}" }
    } else if card >= 52 {
        { ..m, last_msg: "ERROR: invalid_card" }
    } else if !List.any(hand, |c| c == card) {
        { ..m, last_msg: "ERROR: card_not_in_hand" }
    } else if List.len(m.trick_cards) > 0 and has_suit and card / 13 != lead_suit {
        { ..m, last_msg: "ERROR: must_follow_suit" }
    } else {
        next_hand = List.keep_if(hand, |c| c != card)
        hands = replace_at(m.hands, hand_owner, next_hand)
        cards = List.append(m.trick_cards, card)
        players = List.append(m.trick_players, table_seat)
        all_cards = List.append(m.played_cards, card)
        all_players = List.append(m.played_players, table_seat)
        calls = List.append(m.play_calls, "play ${seat_name(seat)} ${card_name(card)}")
        next = { ..m, hands, trick_cards: cards, trick_players: players, played_cards: all_cards, played_players: all_players, play_calls: calls, dummy_visible: Bool.True }
        if List.len(cards) == 4 {
            winner = trick_winner(cards, players, List.get(cards, 0) ?? 0, m.highest_contract)
            counts = increment_at(m.tricks_taken, winner)
            if List.len(all_cards) >= 52 {
                scored = { ..next, trick_cards: [], trick_players: [], tricks_taken: counts, trick_leader: winner, play_turn: winner }
                declarer_tricks = side_tricks(scored, m.declarer % 2)
                needed = tricks_needed(m.highest_contract)
                points = contract_score(m.highest_contract, m.doubled, declarer_tricks, declarer_vulnerable(m), m.declarer % 2 == 0)
                total_ns = m.score_ns + points.ns
                total_ew = m.score_ew + points.ew
                result = if declarer_tricks >= needed { "made ${U64.to_str(declarer_tricks - needed)}" } else { "down ${U64.to_str(needed - declarer_tricks)}" }
                suffix = if m.doubled == 1 { " X" } else if m.doubled == 2 { " XX" } else { "" }
                { ..scored, score_ns: total_ns, score_ew: total_ew, last_msg: "HAND COMPLETE: ${call_text(m.highest_contract)}${suffix} by ${seat_name(m.declarer)} ${result}, NS +${U64.to_str(points.ns)} EW +${U64.to_str(points.ew)}, totals NS ${U64.to_str(total_ns)} EW ${U64.to_str(total_ew)}" }
            } else {
                { ..next, trick_cards: [], trick_players: [], tricks_taken: counts, trick_leader: winner, play_turn: winner, last_msg: "TRICK WON ${seat_name(winner)}; NEXT ${seat_name(turn_actor(next, winner))}" }
            }
        } else {
            following = (table_seat + 1) % 4
            { ..next, play_turn: following, last_msg: "PLAY ${seat_name(table_seat)} ${card_name(card)}; NEXT ${seat_name(turn_actor(next, following))}" }
        }
    }
}

turn_actor : Model, U64 -> U64
turn_actor = |m, table_seat| if m.dummy_visible and table_seat == (m.declarer + 2) % 4 { m.declarer } else { table_seat }

## Tricks taken by a partnership: parity 0 is NS (seats n/s), 1 is EW.
side_tricks : Model, U64 -> U64
side_tricks = |m, parity|
    (List.get(m.tricks_taken, parity) ?? 0) + (List.get(m.tricks_taken, parity + 2) ?? 0)

## Solo CPU mode: the human is south and the other seats act inside update.
## CPU seats always pass in the auction, so a solo contract is always
## declared by south with north as the human-played dummy.
toggle_cpu : Model -> Model
toggle_cpu = |m|
    if m.cpu {
        { ..m, cpu: Bool.False, last_msg: "CPU off" }
    } else {
        cpu_loop({ ..m, cpu: Bool.True, viewer: "s", last_msg: "CPU on" })
    }

## After a human bid or play, let CPU seats act until it is the human's
## turn again or the hand ends. A rejected command changes nothing.
after_action : Model -> Model
after_action = |m| if Str.starts_with(m.last_msg, "ERROR:") { m } else { cpu_loop(m) }

cpu_should_act : Model -> Bool
cpu_should_act = |m|
    m.cpu and (
        (!m.auction_closed and m.auction_turn != 2)
        or (m.auction_closed and m.highest_contract > 0 and List.len(m.played_cards) < 52 and turn_actor(m, m.play_turn) != 2)
    )

cpu_loop : Model -> Model
cpu_loop = |m|
    if cpu_should_act(m) {
        next = cpu_step(m)
        if Str.starts_with(next.last_msg, "ERROR:") { next } else { cpu_loop(next) }
    } else {
        m
    }

cpu_step : Model -> Model
cpu_step = |m| {
    acted =
        if !m.auction_closed {
            handle_bid({ ..m, viewer: seat_name(m.auction_turn) }, "pass")
        } else {
            handle_play({ ..m, viewer: seat_name(turn_actor(m, m.play_turn)) }, card_name(cpu_card(m)))
        }
    { ..acted, viewer: m.viewer }
}

## The card a CPU seat (or a hint for the controlled hand) chooses: follow
## suit if able; duck under partner's winning card; otherwise play the
## cheapest card that wins the trick, or the lowest legal card. On lead,
## the lowest non-trump card. "Lowest" compares rank first.
cpu_card : Model -> U64
cpu_card = |m| {
    table_seat = m.play_turn
    dummy_seat = (m.declarer + 2) % 4
    owner = if m.dummy_visible and table_seat == dummy_seat { dummy_seat } else { table_seat }
    hand = List.get(m.hands, owner) ?? []
    legal = legal_cards(m, hand)
    trump_suit = contract_strain(m.highest_contract)
    if List.len(m.trick_cards) == 0 {
        non_trump = List.keep_if(legal, |card| card / 13 != trump_suit)
        lowest_card(if List.len(non_trump) > 0 { non_trump } else { legal })
    } else {
        lead_suit = (List.get(m.trick_cards, 0) ?? 0) / 13
        winner = trick_winner(m.trick_cards, m.trick_players, List.get(m.trick_cards, 0) ?? 0, m.highest_contract)
        if winner == (table_seat + 2) % 4 {
            lowest_card(legal)
        } else {
            best = List.fold(m.trick_cards, 0, |acc, card| if card_strength(card, lead_suit, trump_suit) > acc { card_strength(card, lead_suit, trump_suit) } else { acc })
            winners = List.keep_if(legal, |card| card_strength(card, lead_suit, trump_suit) > best)
            if List.len(winners) > 0 { cheapest_winner(winners, lead_suit, trump_suit) } else { lowest_card(legal) }
        }
    }
}

legal_cards : Model, List(U64) -> List(U64)
legal_cards = |m, hand| {
    if List.len(m.trick_cards) == 0 {
        hand
    } else {
        lead_suit = (List.get(m.trick_cards, 0) ?? 0) / 13
        following = List.keep_if(hand, |card| card / 13 == lead_suit)
        if List.len(following) > 0 { following } else { hand }
    }
}

card_strength : U64, U64, U64 -> U64
card_strength = |card, lead_suit, trump_suit|
    if trump_suit < 4 and card / 13 == trump_suit { 100 + card % 13 }
    else if card / 13 == lead_suit { card % 13 + 1 }
    else { 0 }

lowest_card : List(U64) -> U64
lowest_card = |cards|
    List.fold(cards, 99, |best, card|
        if best == 99 or card % 13 < best % 13 or (card % 13 == best % 13 and card < best) { card } else { best })

cheapest_winner : List(U64), U64, U64 -> U64
cheapest_winner = |cards, lead_suit, trump_suit|
    List.fold(cards, 99, |best, card|
        if best == 99 or card_strength(card, lead_suit, trump_suit) < card_strength(best, lead_suit, trump_suit) { card } else { best })

handle_next : Model -> Model
handle_next = |m|
    if hand_complete(m) or (m.auction_closed and m.highest_contract == 0) {
        cpu_loop(deal(m))
    } else {
        { ..m, last_msg: "ERROR: hand_not_complete" }
    }

## A hint reads only the viewer's own hand (or the hand they control in
## play), so it leaks nothing about the hidden hands.
hint_text : Model -> Str
hint_text = |m| {
    seat = seat_index(m.viewer)
    if seat >= 4 {
        "HINT: switch to a seat (as n|e|s|w) for a hint"
    } else if hand_complete(m) or (m.auction_closed and m.highest_contract == 0) {
        "HINT: hand over; type next for the next hand"
    } else if m.auction_closed {
        actor = turn_actor(m, m.play_turn)
        if actor == seat {
            "HINT: play ${card_name(cpu_card(m))}"
        } else {
            "HINT: waiting for ${seat_name(actor)} to play"
        }
    } else {
        hand = List.get(m.hands, seat) ?? []
        points = hand_hcp(hand)
        longest = longest_suit(hand)
        suggestion =
            if points < 12 { "pass" }
            else if points >= 15 and points <= 17 and balanced(hand) { "1NT" }
            else { "1${suit_letter(longest.suit)}" }
        context = if m.highest_contract > 0 { "; current contract ${call_text(m.highest_contract)} to beat" } else { "" }
        "HINT: ${U64.to_str(points)} HCP, longest ${suit_letter(longest.suit)} (${U64.to_str(longest.count)}); suggest ${suggestion}${context}"
    }
}

hand_hcp : List(U64) -> U64
hand_hcp = |hand|
    List.fold(hand, 0, |sum, card| sum + (if card % 13 == 12 { 4 } else if card % 13 == 11 { 3 } else if card % 13 == 10 { 2 } else if card % 13 == 9 { 1 } else { 0 }))

suit_count : List(U64), U64 -> U64
suit_count = |hand, suit| List.len(List.keep_if(hand, |card| card / 13 == suit))

## Longest suit, ties going to the higher suit so a major is suggested
## over a minor of the same length.
longest_suit : List(U64) -> { suit : U64, count : U64 }
longest_suit = |hand|
    List.fold(RocList.indices(4), { suit: 0, count: 0 }, |acc, suit|
        if suit_count(hand, suit) >= acc.count { { suit, count: suit_count(hand, suit) } } else { acc })

balanced : List(U64) -> Bool
balanced = |hand| List.all(RocList.indices(4), |suit| suit_count(hand, suit) >= 2 and suit_count(hand, suit) <= 5)

suit_letter : U64 -> Str
suit_letter = |suit| List.get(["C", "D", "H", "S"], suit) ?? "?"

replace_at : List(List(U64)), U64, List(U64) -> List(List(U64))
replace_at = |items, index, value| List.map(RocList.indices(List.len(items)), |i| if i == index { value } else { List.get(items, i) ?? [] })

increment_at : List(U64), U64 -> List(U64)
increment_at = |items, index| List.map(RocList.indices(List.len(items)), |i| (List.get(items, i) ?? 0) + if i == index { 1 } else { 0 })

trick_winner : List(U64), List(U64), U64, U64 -> U64
trick_winner = |cards, players, first_card, contract| {
    lead_suit = first_card / 13
    trump_suit = (contract - 1) % 5
    best = List.fold(RocList.indices(List.len(cards)), { index: 0, strength: 0 }, |acc, i| {
        card = List.get(cards, i) ?? 0
        strength = card_strength(card, lead_suit, trump_suit)
        if strength > acc.strength { { index: i, strength } } else { acc }
    })
    List.get(players, best.index) ?? 0
}

view : Model -> Str
view = |m| Str.join_with(projection(m), "\n")

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

projection : Model -> List(Str)
projection = |m| table_lines(m, ["[bid pass] [hint] [cpu] [next] [help]"])

table_lines : Model, List(Str) -> List(Str)
table_lines = |m, controls| {
    hands = projected_hands(m)
    before_reveal = [
        "Bridge hand ${U64.to_str(m.hand_no)}",
        "viewer ${m.viewer}",
        "north: ${visible_hand(hands, 0)}",
        "east: ${visible_hand(hands, 1)}",
        "south: ${visible_hand(hands, 2)}",
        "west: ${visible_hand(hands, 3)}",
        "auction: ${auction_text(m)}",
        "auction turn: ${seat_name(m.auction_turn)}",
        "declarer: ${if m.declarer < 4 { seat_name(m.declarer) } else { "-" }}",
        "play turn: ${if m.auction_closed and m.highest_contract > 0 and List.len(m.played_cards) < 52 { seat_name(turn_actor(m, m.play_turn)) } else { "-" }}",
        "trick: ${cards_text(m.trick_cards)}",
        "dummy visible: ${if m.dummy_visible { "yes" } else { "no" }}",
        "deck commitment ${m.commitment}",
    ]
    reveal = if hand_complete(m) {
        [
            "revealed deck: ${cards_text(m.deck)}",
            "reveal commitment: ${if deck_commitment_valid(m) { "verified" } else { "INVALID" }}",
        ]
    } else {
        []
    }
    status = [
        contract_line(m),
        "score: NS ${U64.to_str(m.score_ns)} EW ${U64.to_str(m.score_ew)}; vulnerability: ${vul_text(m.hand_no)}",
        "cpu: ${if m.cpu { "on (you are south)" } else { "off" }}",
    ]
    List.concat(List.concat(List.concat(before_reveal, reveal), status), List.append(controls, m.last_msg))
}

## Only offer moves for the current viewer. Seat changes remain explicit,
## including when declarer plays from dummy after the opening lead.
action_view : Model -> Str
action_view = |m| {
    lines = table_lines(m, [])
    root = Ui.document([Ui.page("Bridge", List.map(lines, |line| Ui.text(line)))])
    finished = hand_complete(m) or (m.auction_closed and m.highest_contract == 0)
    actor = if m.auction_closed { turn_actor(m, m.play_turn) } else { m.auction_turn }
    moves = if finished {
        [Ui.action("next", "next", "Next hand")]
    } else if actor != seat_index(m.viewer) {
        seat = seat_name(actor)
        [Ui.action("seat", "as ${seat}", "Switch to ${seat}")]
    } else if m.auction_closed {
        hand = List.get(m.hands, m.play_turn) ?? []
        List.map(legal_cards(m, hand), |card| {
            name = card_name(card)
            Ui.action(name, "play ${name}", "Play ${name}")
        })
    } else {
        bids = List.keep_if(contract_calls, |call| call_rank(call) > m.highest_contract)
        special = List.keep_if(["double", "redouble"], |call|
            List.len(handle_bid(m, call).auction_calls) > List.len(m.auction_calls))
        List.map(List.concat(List.concat(["pass"], special), bids), |call|
            Ui.action(call, "bid ${call}", "Bid ${call}"))
    }
    tools = [
        Ui.action("cpu", "cpu", if m.cpu { "CPU off" } else { "CPU on" }),
        Ui.action("help", "help", "Help"),
    ]
    options = if !finished and actor == seat_index(m.viewer) {
        List.append(tools, Ui.action("hint", "hint", "Hint"))
    } else { tools }
    Ui.render_json(Ui.doc("Bridge", root, List.concat(options, moves)))
}

contract_line : Model -> Str
contract_line = |m| {
    suffix = if m.doubled == 1 { " X" } else if m.doubled == 2 { " XX" } else { "" }
    if m.auction_closed and m.highest_contract == 0 {
        "contract: passed out; type next"
    } else if m.highest_contract == 0 {
        "contract: none"
    } else if !m.auction_closed {
        "contract: ${call_text(m.highest_contract)}${suffix} by ${seat_name(m.highest_bidder)} (auction open); needs ${U64.to_str(tricks_needed(m.highest_contract))} tricks"
    } else {
        needed = tricks_needed(m.highest_contract)
        declarer_tricks = side_tricks(m, m.declarer % 2)
        defender_tricks = side_tricks(m, (m.declarer + 1) % 2)
        needs_more = if needed > declarer_tricks { needed - declarer_tricks } else { 0 }
        to_set = 14 - needed
        defenders_need = if needs_more == 0 or to_set <= defender_tricks { 0 } else { to_set - defender_tricks }
        "contract: ${call_text(m.highest_contract)}${suffix} by ${seat_name(m.declarer)}; needs ${U64.to_str(needed)} tricks; tricks NS ${U64.to_str(side_tricks(m, 0))} EW ${U64.to_str(side_tricks(m, 1))}; declarer side needs ${U64.to_str(needs_more)} more; defenders need ${U64.to_str(defenders_need)} to set"
    }
}

## Only the bound seat and the dummy after its opening lead are visible.
## A spectator has no own hand, but can see the same public dummy. An
## invalid seat is not implicitly a spectator. The shared typed rows
## retain counts without passing hidden cards to the formatter.
projected_hands : Model -> List(HiddenView.Hand(U64))
projected_hands = |m| {
    own = seat_index(m.viewer)
    if own >= 4 and m.viewer != "spectator" {
        HiddenView.concealed(m.hands)
    } else {
        flags = List.map(RocList.indices(4), |seat|
            own == seat or (m.dummy_visible and m.declarer < 4 and seat == (m.declarer + 2) % 4))
        bound = if own < 4 { own } else { 0 }
        HiddenView.by_visibility(bound, flags, m.hands)
    }
}

visible_hand : List(HiddenView.Hand(U64)), U64 -> Str
visible_hand = |hands, seat| match (List.get(hands, seat) ?? Redacted(0)) {
    Visible(cards) => cards_text(cards)
    Redacted(count) => "${U64.to_str(count)} cards"
}

auction_text : Model -> Str
auction_text = |m| {
    dealer = (m.hand_no + 3) % 4
    Str.join_with(List.map(RocList.indices(List.len(m.auction_calls)), |i| "${seat_name((dealer + i) % 4)}:${List.get(m.auction_calls, i) ?? "?"}"), " ")
}

hand_complete : Model -> Bool
hand_complete = |m| List.len(m.played_cards) >= 52

## The oracle is the same canonical preimage sealed at deal time. The deck
## stays private during play and is disclosed only after all 52 cards are played.
deck_commitment_valid : Model -> Bool
deck_commitment_valid = |m|
    m.commitment == Blake3.hash_bytes(Str.to_utf8("bridge hand ${U64.to_str(m.hand_no)} ${cards_text(m.deck)}"))

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score_ns\":", d, "")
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
id_raw_records = |m| {
    ar_complete = hand_complete(m)
    ar_passed_out = m.auction_closed and m.highest_contract == 0
    ar_outcome = if ar_complete {
        if m.score_ns > m.score_ew { "ns_wins" } else if m.score_ew > m.score_ns { "ew_wins" } else { "completed" }
    } else if ar_passed_out {
        "draw"
    } else {
        "in_progress"
    }
    ar_score = if m.cpu { m.score_ns } else if m.score_ns >= m.score_ew { m.score_ns } else { m.score_ew }
    ar_eligible = deck_commitment_valid(m)
    ar_tricks_ns = side_tricks(m, 0)
    ar_tricks_ew = side_tricks(m, 1)
    ar_summary = "Bridge hand ${U64.to_str(m.hand_no)} NS ${U64.to_str(m.score_ns)} - EW ${U64.to_str(m.score_ew)}"
    before_reveal = [
    { key: "game", value: RocJson.String("bridge") },
    { key: "hand", value: RocJson.Number(U64.to_str(m.hand_no)) },
    { key: "hand_counts", value: RocJson.Array(List.map(m.hands, |hand| RocJson.Number(U64.to_str(List.len(hand))))) },
    { key: "deck_commitment", value: RocJson.String(m.commitment) },
    { key: "auction_calls", value: RocJson.from_strings(m.auction_calls) },
    { key: "contract", value: RocJson.String(if m.highest_contract == 0 { "" } else { call_text(m.highest_contract) }) },
    { key: "doubled", value: RocJson.Number(U64.to_str(m.doubled)) },
    { key: "auction_closed", value: RocJson.Bool(m.auction_closed) },
    { key: "declarer", value: RocJson.String(if m.declarer < 4 { seat_name(m.declarer) } else { "" }) },
    { key: "play_turn", value: RocJson.String(if m.auction_closed and m.highest_contract > 0 and List.len(m.played_cards) < 52 { seat_name(turn_actor(m, m.play_turn)) } else { "" }) },
    { key: "hand_complete", value: RocJson.Bool(ar_complete) },
    { key: "trick_cards", value: RocJson.Array(List.map(m.trick_cards, |card| RocJson.String(card_name(card)))) },
    { key: "trick_players", value: RocJson.Array(List.map(m.trick_players, |seat| RocJson.String(seat_name(seat)))) },
    { key: "played_cards", value: RocJson.Array(List.map(m.played_cards, |card| RocJson.String(card_name(card)))) },
    { key: "played_players", value: RocJson.Array(List.map(m.played_players, |seat| RocJson.String(seat_name(seat)))) },
    { key: "tricks_taken", value: RocJson.Array(List.map(m.tricks_taken, |count| RocJson.Number(U64.to_str(count)))) },
    { key: "dummy_visible", value: RocJson.Bool(m.dummy_visible) },
    { key: "score_ns", value: RocJson.Number(U64.to_str(m.score_ns)) },
    { key: "score_ew", value: RocJson.Number(U64.to_str(m.score_ew)) },
    { key: "cpu", value: RocJson.Bool(m.cpu) },
    { key: "vulnerability", value: RocJson.String(vul_text(m.hand_no)) },
    { key: "tricks_needed", value: RocJson.Number(U64.to_str(tricks_needed(m.highest_contract))) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("bridge") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array([RocJson.String("NS"), RocJson.String("EW")]) },
            { key: "score", value: RocJson.Number(U64.to_str(ar_score)) },
            { key: "outcome", value: RocJson.String(ar_outcome) },
            { key: "leaderboard_eligible", value: RocJson.Bool(ar_eligible) },
            { key: "hand", value: RocJson.Number(U64.to_str(m.hand_no)) },
            { key: "score_ns", value: RocJson.Number(U64.to_str(m.score_ns)) },
            { key: "score_ew", value: RocJson.Number(U64.to_str(m.score_ew)) },
            { key: "tricks_ns", value: RocJson.Number(U64.to_str(ar_tricks_ns)) },
            { key: "tricks_ew", value: RocJson.Number(U64.to_str(ar_tricks_ew)) },
            { key: "summary", value: RocJson.String(ar_summary) },
        ]),
    },
    ]
    reveal = if ar_complete {
        [
            { key: "revealed_deck", value: RocJson.Array(List.map(m.deck, |card| RocJson.String(card_name(card)))) },
            { key: "reveal_commitment_valid", value: RocJson.Bool(ar_eligible) },
        ]
    } else {
        []
    }
    RocJson.encode_or(RocJson.Object(List.concat(before_reveal, reveal)), "{}")
}

wants : Model -> Str
wants = |_m| "{}"

## Replay reproduces the last successful bid or play. Seat switches, help and
## rejected commands change the visible message without adding to that log.
## Only known messages can override replay. Never save raw user commands.
is_notice : Str, Str -> Bool
is_notice = |viewer, msg|
    msg == "VIEWER ${viewer}" or msg == help_text or msg == "BYE bridge"
    or msg == "CPU on" or msg == "CPU off" or Str.starts_with(msg, "HINT ") or Str.starts_with(msg, "HINT:")
    or List.any(seat_names, |seat| msg == "ERROR: not_your_turn ${seat}")
    or List.any([
        "invalid_viewer", "invalid_seed", "unknown_command", "auction_closed",
        "spectator_cannot_bid", "invalid_call", "bid_not_higher", "double_without_contract",
        "already_doubled", "double_same_partnership", "invalid_redouble", "hand_complete",
        "no_contract", "spectator_cannot_play", "invalid_card", "card_not_in_hand", "must_follow_suit", "hand_not_complete",
    ], |reason| msg == "ERROR: ${reason}")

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
id_raw_snapshot = |m| {
    fields = [
        { key: "v", value: RocJson.String("BRIDGE2") },
        { key: "seed", value: RocJson.Number(U64.to_str(m.seed)) },
        { key: "hand_no", value: RocJson.Number(U64.to_str(m.hand_no)) },
        { key: "viewer", value: RocJson.String(m.viewer) },
        { key: "cpu", value: RocJson.Bool(m.cpu) },
        { key: "score_ns", value: RocJson.Number(U64.to_str(m.score_ns)) },
        { key: "score_ew", value: RocJson.Number(U64.to_str(m.score_ew)) },
        { key: "auction_calls", value: RocJson.from_strings(m.auction_calls) },
        { key: "play_calls", value: RocJson.from_strings(m.play_calls) },
    ]
    saved = if is_notice(m.viewer, m.last_msg) {
        List.append(fields, { key: "notice", value: RocJson.String(m.last_msg) })
    } else { fields }
    RocJson.encode_or(RocJson.Object(saved), "{}")
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    legacy_seed = RocText.digits_u64_or(raw, 12, 0)
    if legacy_seed > 0 {
        init(legacy_seed)
    } else {
        match RocJson.decode(raw) {
            Err(_) => init(0)
            Ok(obj) => {
                seed = RocJson.get_u64_or(obj, "seed", 1000000007)
                viewer = RocJson.get_string_or(obj, "viewer", "n")
                version = RocJson.get_string_or(obj, "v", "")
                hand_no = RocJson.get_u64_or(obj, "hand_no", 1)
                saved_cpu = RocJson.get_bool_or(obj, "cpu", Bool.False)
                # A sentinel default tells a legacy save without cumulative
                # scores (keep the replayed totals) from a saved zero.
                saved_score_ns = RocJson.get_u64_or(obj, "score_ns", 999999999)
                saved_score_ew = RocJson.get_u64_or(obj, "score_ew", 999999999)
                if (version != "BRIDGE1" and version != "BRIDGE2") or seed >= 1000000007 or hand_no == 0 or hand_no > 10000 or (!List.any(seat_names, |seat| seat == viewer) and viewer != "spectator") {
                    init(0)
                } else {
                    # A positive multiple of the modulus saves a zero remainder.
                    # init(0) has a different meaning: choose the default deal.
                    # Replay runs with cpu off so recorded CPU calls do not
                    # act twice; cpu and cumulative scores are applied from
                    # the snapshot afterwards, overriding any score the
                    # replayed final play added again.
                    first = advance_hands(init(if seed == 0 { 1000000007 } else { seed }), hand_no - 1)
                    replayed = List.fold(RocJson.get_array_or(obj, "auction_calls", []), { model: first, valid: Bool.True }, |acc, value| {
                        call = RocJson.as_string_or(value, "")
                        acting = { ..acc.model, viewer: seat_name(acc.model.auction_turn) }
                        next = update(acting, 0, "bid ${call}")
                        { model: next, valid: acc.valid and !Str.starts_with(next.last_msg, "ERROR:") }
                    })
                    played = List.fold(RocJson.get_array_or(obj, "play_calls", []), { model: replayed.model, valid: replayed.valid }, |acc, value| {
                        command = Line.parse_line(RocJson.as_string_or(value, ""))
                        acting = { ..acc.model, viewer: List.get(command.args, 0) ?? "" }
                        next = update(acting, 0, "play ${List.get(command.args, 1) ?? ""}")
                        { model: next, valid: acc.valid and !Str.starts_with(next.last_msg, "ERROR:") }
                    })
                    notice = RocJson.get_string_or(obj, "notice", "")
                    restored = {
                        ..played.model,
                        viewer,
                        cpu: saved_cpu,
                        score_ns: if saved_score_ns == 999999999 { played.model.score_ns } else { saved_score_ns },
                        score_ew: if saved_score_ew == 999999999 { played.model.score_ew } else { saved_score_ew },
                    }
                    if !played.valid { init(0) }
                    else if is_notice(viewer, notice) { { ..restored, last_msg: notice } }
                    else { restored }
                }
            }
        }
    }
}

advance_hands : Model, U64 -> Model
advance_hands = |m, extra| if extra == 0 { m } else { advance_hands(deal(m), extra - 1) }

cards_text : List(U64) -> Str
cards_text = |cards| Str.join_with(List.map(cards, card_name), " ")

card_name : U64 -> Str
card_name = |card| {
    ranks = ["2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K", "A"]
    suits = ["C", "D", "H", "S"]
    "${List.get(ranks, card % 13) ?? "?"}${List.get(suits, card / 13) ?? "?"}"
}

parse_card : Str -> U64
parse_card = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len < 2 or len > 3 {
        99
    } else {
        suit_byte = List.get(bytes, len - 1) ?? 0
        suit = if suit_byte == 67 { 0 } else if suit_byte == 68 { 1 } else if suit_byte == 72 { 2 } else if suit_byte == 83 { 3 } else { 99 }
        rank = if len == 2 { rank_from_byte(List.get(bytes, 0) ?? 0) } else if List.get(bytes, 0) == Ok(49) and List.get(bytes, 1) == Ok(48) { 8 } else { 99 }
        if rank < 13 and suit < 4 { suit * 13 + rank } else { 99 }
    }
}

rank_from_byte : U8 -> U64
rank_from_byte = |b| {
    if b >= 50 and b <= 57 { (b - 50).to_u64() }
    else if b == 74 { 9 }
    else if b == 81 { 10 }
    else if b == 75 { 11 }
    else if b == 65 { 12 }
    else { 99 }
}

seat_index : Str -> U64
seat_index = |s| if s == "n" { 0 } else if s == "e" { 1 } else if s == "s" { 2 } else if s == "w" { 3 } else { 4 }

parse_u64 : Str -> U64
parse_u64 = |s| RocText.digits_u64_or(s, 12, 0)

expect {
    # The oracle is the 52-card deck permutation: each seat has 13 cards,
    # all cards are unique, and only that seat's projection contains its hand.
    m = init(17)
    n = Str.join_with(projection({ ..m, viewer: "n" }), "\n")
    e = Str.join_with(projection({ ..m, viewer: "e" }), "\n")
    all = List.concat(List.concat(List.get(m.hands, 0) ?? [], List.get(m.hands, 1) ?? []), List.concat(List.get(m.hands, 2) ?? [], List.get(m.hands, 3) ?? []))
    m.hand_no == 1
    and List.all(m.hands, |h| List.len(h) == 13)
    and List.len(m.deck) == 52
    and List.all(all, |card| List.len(List.keep_if(all, |other| other == card)) == 1)
    and Str.contains(n, cards_text(List.get(m.hands, 0) ?? []))
    and !Str.contains(n, cards_text(List.get(m.hands, 1) ?? []))
    and Str.contains(e, cards_text(List.get(m.hands, 1) ?? []))
    and m.commitment != ""
}

# Swapping hidden cards between opponents preserves the count and visible
# hand projection, including when the dummy is public; opening that same
# opponent's own view distinguishes the two deals. No commitment or
# gameplay changes are needed for this isolated projection witness.
expect {
    a = { ..init(17), viewer: "n", declarer: 0, hands: [[0, 1], [2, 3], [4, 5], [6, 7]] }
    b = { ..a, hands: [[0, 1], [2, 6], [4, 5], [3, 7]] }
    open_a = { ..a, dummy_visible: Bool.True }
    open_b = { ..b, dummy_visible: Bool.True }
    projection(a) == projection(b)
    and projection(open_a) == projection(open_b)
    and projection({ ..a, viewer: "e" }) != projection({ ..b, viewer: "e" })
    and List.map(RocList.indices(4), |i| visible_hand(projected_hands({ ..open_a, viewer: "spectator" }), i)) == ["2 cards", "2 cards", cards_text([4, 5]), "2 cards"]
    and List.map(RocList.indices(4), |i| visible_hand(projected_hands({ ..open_a, viewer: "invalid" }), i)) == ["2 cards", "2 cards", "2 cards", "2 cards"]
}

## Golden deal: seed 17, hand 1 is the same 52-card order it was before the
## deal moved to the shared id-cards package.
expect shuffled(17, 1) == [36, 43, 33, 34, 41, 21, 37, 22, 26, 44, 19, 47, 7, 20, 9, 23, 4, 12, 0, 3, 49, 2, 40, 32, 25, 46, 17, 28, 51, 15, 11, 38, 13, 42, 16, 31, 39, 35, 48, 5, 50, 24, 45, 18, 29, 30, 14, 8, 1, 6, 27, 10]

## SHA-256 oracle and deterministic restore: this pins the digest implementation
## and verifies the seeded deal can be reconstructed exactly.
expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"

expect {
    original = init(31)
    restored = restore(snapshot(original))
    legacy = restore("31")
    restored.deck == original.deck
    and restored.commitment == original.commitment
    and restored.hands == original.hands
    and legacy.deck == original.deck
    and legacy.commitment == original.commitment
    and legacy.hands == original.hands
}

## Oracle: a restored game follows the same visible and public transcript
## as uninterrupted play, including feedback between successful actions.
expect {
    steps = [
        "bid 1C", "as e", "bid pass", "as s", "bid pass", "as w", "bid pass",
        "as e", "play 8C", "as n", "as spectator", "play 9D", "help", "quit",
    ]
    start = init(41)
    result = List.fold(steps, { live: start, loaded: start, exact: Bool.True }, |acc, command| {
        live = update(acc.live, 1, command)
        saved = snapshot(update(acc.loaded, 1, command))
        loaded = restore(saved)
        exact = view(loaded) == view(live) and records(loaded) == records(live) and snapshot(loaded) == saved
        { live, loaded, exact: acc.exact and exact }
    })
    result.exact and result.loaded.dummy_visible and List.len(result.loaded.played_cards) == 1
}

## Oracle: a zero seed remainder is a real deal, distinct from the default
## deal. Old saves without notice fields and unknown notices use replay.
expect {
    zero = init(1000000007)
    legacy = restore("{\"v\":\"BRIDGE2\",\"seed\":41,\"viewer\":\"n\",\"auction_calls\":[],\"play_calls\":[]}")
    unknown = restore("{\"v\":\"BRIDGE2\",\"seed\":41,\"viewer\":\"n\",\"notice\":\"forged\"}")
    view(restore(snapshot(zero))) == view(zero)
    and view(legacy) == view(init(41))
    and view(unknown) == view(legacy)
}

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

## The oracle is the Bridge bidding order and contract ranking: a bid must be
## higher than the last contract, each accepted call advances one seat, and
## three passes after a bid close the auction.
expect {
    north = update(init(17), 0, "bid 1C")
    out_of_turn = update(north, 0, "bid 1D")
    east = update(north, 0, "as e")
    east_bid = update(east, 0, "bid 1D")
    south = update(east_bid, 0, "as s")
    rejected = update(south, 0, "bid 1C")
    south_pass = update(rejected, 0, "bid pass")
    west_pass = update({ ..south_pass, viewer: "w" }, 0, "bid pass")
    north_pass = update({ ..west_pass, viewer: "n" }, 0, "bid pass")
    Str.contains(north.last_msg, "BID n 1C NEXT e")
    and Str.contains(out_of_turn.last_msg, "ERROR: not_your_turn e")
    and Str.contains(east_bid.last_msg, "BID e 1D NEXT s")
    and Str.contains(rejected.last_msg, "ERROR: bid_not_higher")
    and Str.contains(records(rejected), "1C")
    and Str.contains(north_pass.last_msg, "CONTRACT 1D")
    and Str.contains(north_pass.last_msg, "AUCTION CLOSED")
}

## The oracle is Bridge partnership law: only the opponents of the current
## contract may double, only its partnership may redouble, and three passes
## after the redouble close the doubled state; snapshots replay public calls.
expect {
    opening = update(init(23), 0, "bid 1NT")
    east = update({ ..opening, viewer: "e" }, 0, "bid double")
    south = update({ ..east, viewer: "s" }, 0, "bid redouble")
    west = update({ ..south, viewer: "w" }, 0, "bid pass")
    north = update({ ..west, viewer: "n" }, 0, "bid pass")
    closed = update({ ..north, viewer: "e" }, 0, "bid pass")
    restored = restore(snapshot(closed))
    Str.contains(closed.last_msg, "CONTRACT 1NT XX")
    and Str.contains(records(closed), "XX")
    and closed.auction_closed
    and restored.auction_closed
    and restored.highest_contract == closed.highest_contract
    and List.len(restored.auction_calls) == List.len(closed.auction_calls)
    and restored.viewer == closed.viewer
    and snapshot(restored) == snapshot(closed)
}

## Opening-lead oracle: after a contract closes, only the opening leader can
## play a card; the dummy's hand becomes public at that moment, never before.
expect {
    n = update(init(41), 0, "bid 1C")
    e = update({ ..n, viewer: "e" }, 0, "bid pass")
    s = update({ ..e, viewer: "s" }, 0, "bid pass")
    closed = update({ ..s, viewer: "w" }, 0, "bid pass")
    dummy_before = projection({ ..closed, viewer: "e" })
    opening_leader = { ..closed, viewer: "e" }
    card = List.first(List.get(opening_leader.hands, 1) ?? []) ?? 0
    played = update(opening_leader, 0, "play ${card_name(card)}")
    dummy_hand = List.get(played.hands, 2) ?? []
    dummy_card = List.first(List.keep_if(dummy_hand, |c| c / 13 == card / 13)) ?? (List.first(dummy_hand) ?? 0)
    dummy_play = update({ ..played, viewer: "n" }, 0, "play ${card_name(dummy_card)}")
    restored = restore(snapshot(dummy_play))
    wrong_turn = update({ ..closed, viewer: "n" }, 0, "play ${card_name(List.first(List.get(closed.hands, 0) ?? []) ?? 0)}")
    Str.contains(closed.last_msg, "CONTRACT 1C")
    and !Str.contains(Str.join_with(dummy_before, "\n"), cards_text(List.get(closed.hands, 2) ?? []))
    and Str.contains(played.last_msg, "PLAY e")
    and Str.contains(Str.join_with(projection(played), "\n"), cards_text(List.get(played.hands, 2) ?? []))
    and Str.contains(dummy_play.last_msg, "PLAY s")
    and List.len(List.get(dummy_play.hands, 2) ?? []) == 12
    and restored.played_cards == dummy_play.played_cards
    and restored.trick_cards == dummy_play.trick_cards
    and restored.dummy_visible
    and snapshot(restored) == snapshot(dummy_play)
    and Str.contains(records(played), "dummy_visible")
    and Str.contains(wrong_turn.last_msg, "ERROR: not_your_turn e")
}

## Card syntax accepts rank+suit or 10+suit, not ambiguous three-byte forms.
expect {
    parse_card("10S") == 47
    and parse_card("9DS") == 99
    and parse_card("A5H") == 99
    and parse_card("AS") == 51
}

## Declarer controls dummy in an actual trick; when dummy wins, public turn
## reporting names the declarer who must lead from dummy next.
expect {
    state = { ..init(47), auction_closed: Bool.True, highest_contract: 1, declarer: 0, play_turn: 1, hands: [[14], [0], [12], [13]] }
    opening = update({ ..state, viewer: "e" }, 0, "play 2C")
    dummy = update({ ..opening, viewer: "n" }, 0, "play AC")
    west = update({ ..dummy, viewer: "w" }, 0, "play 2D")
    won_by_dummy = update({ ..west, viewer: "n" }, 0, "play 3D")
    turn_actor(won_by_dummy, won_by_dummy.play_turn) == 0
    and Str.contains(won_by_dummy.last_msg, "TRICK WON s; NEXT n")
    and Str.contains(Str.join_with(projection(won_by_dummy), "\n"), "play turn: n")
    and Str.contains(records(won_by_dummy), "play_turn")
}

## Malformed card commands are rejected before touching a hand or trick.
expect {
    state = { ..init(47), viewer: "e", auction_closed: Bool.True, highest_contract: 1, declarer: 0, play_turn: 1 }
    rejected = update(state, 0, "play 9DS")
    Str.contains(rejected.last_msg, "ERROR: invalid_card")
    and List.len(rejected.played_cards) == 0
}

## The oracle is the deal-time SHA-256 preimage: before the 52nd play public
## records reveal no deck; after hand completion the full deck is disclosed
## and its commitment must verify.
expect {
    dealt = init(53)
    before = records(dealt)
    completed_state = { ..dealt, viewer: "n", auction_closed: Bool.True, highest_contract: 1, declarer: 0, play_turn: 0, dummy_visible: Bool.True, hands: [[], [], [], []], trick_cards: [], trick_players: [], played_cards: dealt.deck, played_players: List.repeat(0, 52) }
    complete_record = records(completed_state)
    completed_projection = Str.join_with(projection({ ..completed_state, viewer: "spectator" }), "\n")
    tampered_deck = List.map(RocList.indices(52), |i| if i == 0 { (List.get(dealt.deck, i) ?? 0) + 1 } else { List.get(dealt.deck, i) ?? 0 })
    tampered_record = records({ ..completed_state, deck: tampered_deck })
    state = { ..dealt, viewer: "n", auction_closed: Bool.True, highest_contract: 1, declarer: 0, play_turn: 0, dummy_visible: Bool.True, hands: [[3], [], [], []], trick_cards: [0, 1, 2], trick_players: [1, 2, 3], played_cards: List.repeat(0, 51), played_players: List.repeat(0, 51) }
    completed = update(state, 0, "play 5C")
    Str.contains(completed.last_msg, "HAND COMPLETE")
    and List.len(completed.trick_cards) == 0
    and Str.contains(records(completed), "\"hand_complete\":true")
    and Str.contains(records(completed), "\"revealed_deck\"")
    and Str.contains(records(completed), "\"reveal_commitment_valid\":true")
    and Str.contains(records(completed), "\"play_turn\":\"\"")
    and Str.contains(Str.join_with(projection(completed), "\n"), "play turn: -")
    and Str.contains(update(completed, 0, "play 2C").last_msg, "ERROR: hand_complete")
    and !Str.contains(before, "revealed_deck")
    and Str.contains(complete_record, "\"revealed_deck\"")
    and Str.contains(complete_record, "\"reveal_commitment_valid\":true")
    and Str.contains(completed_projection, "revealed deck:")
    and Str.contains(tampered_record, "\"reveal_commitment_valid\":false")
}

## Trick winner follows Bridge strain rules: a trump beats the led suit, and
## no-trump contracts compare only cards in the led suit.
expect {
    trick_winner([12, 13, 25, 0], [0, 1, 2, 3], 12, 2) == 2
    and trick_winner([2, 12, 13, 0], [0, 1, 2, 3], 2, 5) == 1
}

## A complete trick visits dummy, West, then declarer; its winner leads next.
expect {
    n = update(init(43), 0, "bid 1C")
    e = update({ ..n, viewer: "e" }, 0, "bid pass")
    s = update({ ..e, viewer: "s" }, 0, "bid pass")
    closed = update({ ..s, viewer: "w" }, 0, "bid pass")
    east_card = List.first(List.get(closed.hands, 1) ?? []) ?? 0
    opened = update({ ..closed, viewer: "e" }, 0, "play ${card_name(east_card)}")
    suit = east_card / 13
    dummy_hand = List.get(opened.hands, 2) ?? []
    dummy_card = List.first(List.keep_if(dummy_hand, |c| c / 13 == suit)) ?? (List.first(dummy_hand) ?? 0)
    dummy_play = update({ ..opened, viewer: "n" }, 0, "play ${card_name(dummy_card)}")
    west_hand = List.get(dummy_play.hands, 3) ?? []
    west_card = List.first(List.keep_if(west_hand, |c| c / 13 == suit)) ?? (List.first(west_hand) ?? 0)
    west_play = update({ ..dummy_play, viewer: "w" }, 0, "play ${card_name(west_card)}")
    north_hand = List.get(west_play.hands, 0) ?? []
    north_card = List.first(List.keep_if(north_hand, |c| c / 13 == suit)) ?? (List.first(north_hand) ?? 0)
    completed = update({ ..west_play, viewer: "n" }, 0, "play ${card_name(north_card)}")
    List.len(completed.trick_cards) == 0
    and List.len(completed.played_cards) == 4
    and List.fold(completed.tricks_taken, 0, |sum, count| sum + count) == 1
    and completed.play_turn == completed.trick_leader
}

## The follow-suit oracle uses a lead in a suit held by South: an off-suit
## card is refused while South still has a card in the led suit.
expect {
    n = update(init(41), 0, "bid 1C")
    e = update({ ..n, viewer: "e" }, 0, "bid pass")
    s = update({ ..e, viewer: "s" }, 0, "bid pass")
    closed = update({ ..s, viewer: "w" }, 0, "bid pass")
    east_hand = List.get(closed.hands, 1) ?? []
    south_hand = List.get(closed.hands, 2) ?? []
    candidate = List.first(List.keep_if(east_hand, |c| List.any(south_hand, |other| other / 13 == c / 13))) ?? 99
    lead = update({ ..closed, viewer: "e" }, 0, "play ${card_name(candidate)}")
    off_suit = List.first(List.keep_if(south_hand, |c| c / 13 != candidate / 13)) ?? 99
    rejected = update({ ..lead, viewer: "n" }, 0, "play ${card_name(off_suit)}")
    candidate < 52
    and off_suit < 52
    and Str.contains(rejected.last_msg, "ERROR: must_follow_suit")
    and rejected.trick_cards == lead.trick_cards
}

## Four opening passes are the passed-out auction; no contract is invented.
expect {
    n = update(init(29), 0, "bid pass")
    e = update({ ..n, viewer: "e" }, 0, "bid pass")
    s = update({ ..e, viewer: "s" }, 0, "bid pass")
    w = update({ ..s, viewer: "w" }, 0, "bid pass")
    Str.contains(w.last_msg, "PASSED OUT")
    and w.highest_contract == 0
    and w.auction_closed
}

## Duplicate scoring oracle: game/part-score/slam bonuses, doubled insult
## and undertrick penalties, and the vulnerability rotation by hand number.
## Contract ranks: 1C=1, 3NT=15, 4H=18, 4S=19, 6S=29.
expect {
    three_nt = contract_score(15, 0, 9, Bool.False, Bool.True)
    four_spades_over = contract_score(19, 0, 11, Bool.False, Bool.True)
    one_club = contract_score(1, 0, 7, Bool.False, Bool.True)
    six_spades_vul = contract_score(29, 0, 12, Bool.True, Bool.True)
    four_hearts_doubled_down = contract_score(18, 1, 8, Bool.False, Bool.True)
    three_nt_down_vul = contract_score(15, 0, 8, Bool.True, Bool.False)
    one_nt_redoubled = contract_score(5, 2, 7, Bool.False, Bool.False)
    three_nt.ns == 400 and three_nt.ew == 0
    and four_spades_over.ns == 450 and four_spades_over.ew == 0
    and one_club.ns == 70 and one_club.ew == 0
    and six_spades_vul.ns == 1430 and six_spades_vul.ew == 0
    and four_hearts_doubled_down.ns == 0 and four_hearts_doubled_down.ew == 300
    and three_nt_down_vul.ns == 100 and three_nt_down_vul.ew == 0
    and one_nt_redoubled.ns == 0 and one_nt_redoubled.ew == 560
    and vul_text(1) == "none" and vul_text(2) == "NS" and vul_text(3) == "EW"
    and vul_text(4) == "both" and vul_text(5) == "none"
}

## Scoring lands in the cumulative totals on the 52nd card, next deals the
## following hand (NS vulnerable) keeping those totals, and a snapshot of
## the snapshot carries the saved totals (restore replays reachable
## auctions/plays and applies them without re-adding).
expect {
    dealt = init(53)
    state = { ..dealt, viewer: "n", auction_closed: Bool.True, highest_contract: 1, declarer: 0, play_turn: 0, dummy_visible: Bool.True, hands: [[3], [], [], []], trick_cards: [0, 1, 2], trick_players: [1, 2, 3], played_cards: List.repeat(0, 51), played_players: List.repeat(0, 51), tricks_taken: [6, 0, 0, 0] }
    completed = update(state, 0, "play 5C")
    following = update(completed, 0, "next")
    Str.contains(completed.last_msg, "HAND COMPLETE: 1C by n made 0, NS +70 EW +0, totals NS 70 EW 0")
    and completed.score_ns == 70 and completed.score_ew == 0
    and Str.contains(snapshot(completed), "\"score_ns\":70")
    and following.hand_no == 2 and following.score_ns == 70 and following.score_ew == 0
    and List.len(following.auction_calls) == 0 and List.len(following.played_cards) == 0
    and Str.contains(Str.join_with(projection(following), "\n"), "vulnerability: NS")
    and Str.contains(Str.join_with(projection(following), "\n"), "[bid pass] [hint] [cpu] [next] [help]")
    and Str.contains(records(following), "\"score_ns\":70")
    and Str.contains(records(following), "\"vulnerability\":\"NS\"")
    and Str.contains(records(following), "\"tricks_needed\":0")
    and Str.contains(update(dealt, 0, "next").last_msg, "ERROR: hand_not_complete")
}

## Next also follows a passed-out auction, preserving cumulative scores.
expect {
    n = update(init(29), 0, "bid pass")
    e = update({ ..n, viewer: "e" }, 0, "bid pass")
    s = update({ ..e, viewer: "s" }, 0, "bid pass")
    w = update({ ..s, viewer: "w", score_ns: 400, score_ew: 100 }, 0, "bid pass")
    following = update(w, 0, "next")
    Str.contains(w.last_msg, "PASSED OUT")
    and Str.contains(w.last_msg, "next")
    and following.hand_no == 2
    and following.score_ns == 400 and following.score_ew == 100
    and !following.auction_closed and following.highest_contract == 0
    and List.all(following.hands, |hand| List.len(hand) == 13)
}

## Solo CPU oracle: turning cpu on makes the human south, CPU seats pass
## around to south, south's 1NT is passed out by the CPU seats, west leads,
## and control returns to south to play dummy. The snapshot round-trips
## cpu mode and scores, and toggling cpu off is a saved notice.
expect {
    cpu_on = update(init(17), 0, "cpu")
    hinted = update(cpu_on, 0, "hint")
    bid = update(cpu_on, 0, "bid 1NT")
    play_hint = update(bid, 0, "hint")
    restored = restore(snapshot(bid))
    cpu_off = update(bid, 0, "cpu")
    cpu_on.cpu and cpu_on.viewer == "s"
    and cpu_on.auction_turn == 2 and List.len(cpu_on.auction_calls) == 2
    and Str.contains(hinted.last_msg, "HINT:")
    and Str.contains(hinted.last_msg, "HCP")
    and bid.auction_closed and bid.declarer == 2
    and List.len(bid.played_cards) == 1 and bid.played_players == [3]
    and bid.dummy_visible and turn_actor(bid, bid.play_turn) == 2
    and Str.contains(play_hint.last_msg, "HINT: play")
    and restored.cpu and restored.score_ns == bid.score_ns and restored.score_ew == bid.score_ew
    and restored.played_cards == bid.played_cards and restored.declarer == 2
    and view(restored) == view(bid)
    and snapshot(restored) == snapshot(bid)
    and !cpu_off.cpu and cpu_off.last_msg == "CPU off"
    and view(restore(snapshot(cpu_off))) == view(cpu_off)
    and snapshot(restore(snapshot(cpu_off))) == snapshot(cpu_off)
}

## Hint oracle: only the viewer's own hand counts. Ten HCP with five spades
## suggests pass; a balanced 17 suggests 1NT.
expect {
    weak = { ..init(17), viewer: "s", hands: [[], [], [51, 50, 49, 48, 39, 0, 1, 2, 13, 14, 15, 26, 27], []] }
    update(weak, 0, "hint").last_msg == "HINT: 10 HCP, longest S (5); suggest pass"
}

expect {
    strong = { ..init(17), viewer: "s", hands: [[], [], [51, 50, 39, 38, 37, 26, 24, 13, 14, 0, 1, 2, 3], []] }
    Str.contains(update(strong, 0, "hint").last_msg, "17 HCP")
    and Str.contains(update(strong, 0, "hint").last_msg, "suggest 1NT")
}

expect {
    weak = { ..init(17), viewer: "spectator", hands: [[], [], [51, 50, 49, 48, 39, 0, 1, 2, 13, 14, 15, 26, 27], []] }
    Str.contains(update(weak, 0, "hint").last_msg, "HINT:")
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
    sample = "{\"score_ns\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score_ns\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score_ns\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score_ns\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}

expect {
    ar_init_rec = records(init(1))
    ar_done_rec = records({ ..init(1), played_cards: RocList.indices(52), score_ns: 120, score_ew: 0 })
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"bridge\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"match\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_done_rec, "\"outcome\":\"ns_wins\"")
    and Str.contains(ar_done_rec, "\"score\":120")
}

expect {
    start = init(41)
    bid = update(start, 1, "bid 1C")
    east = update(bid, 1, "as e")
    doubled = update(east, 1, "bid double")
    south = update(doubled, 1, "as s")
    Str.contains(action_view(start), "Bid pass")
    and !Str.contains(action_view(start), "Bid double")
    and !Str.contains(action_view(bid), "Bid pass")
    and Str.contains(action_view(bid), "Switch to e")
    and !Str.contains(action_view(east), "Bid 1C")
    and Str.contains(action_view(east), "Bid double")
    and Str.contains(action_view(south), "Bid redouble")
    and !Str.contains(action_view(south), "Next hand")
}

expect {
    opened = update(init(41), 1, "bid 1C")
    closed = List.fold(["e", "s", "w"], opened, |m, who| update({ ..m, viewer: who }, 1, "bid pass"))
    leader = { ..closed, viewer: "e" }
    led = update(leader, 1, "play ${card_name(cpu_card(leader))}")
    declarer = { ..led, viewer: "n" }
    dummy = List.get(led.hands, 2) ?? []
    legal = legal_cards(led, dummy)
    rendered = action_view(declarer)
    !Str.contains(action_view(closed), "Play ")
    and !Str.contains(action_view(led), "Play ")
    and List.all(led.deck, |card| Str.contains(rendered, "Play ${card_name(card)}\"") == List.any(legal, |allowed| card == allowed))
    and action_view(restore(snapshot(declarer))) == rendered
}

## Both Wasm hosts forward this exact record. The portable document
## exposes legal moves while text hosts keep their line protocol.
expect {
    start = init(41)
    bid = (App.program.update)(start, 1, "bid 1C")
    restored = (App.program.restore)((App.program.snapshot)(bid))
    text = (App.stdio_program.view)(bid)
    Str.contains((App.program.view)(start), "Bid 1C")
    and Str.contains((App.program.view)(restored), "Switch to e")
    and !Str.contains((App.program.view)(restored), "Bid 1C")
    and (App.program.view)(restored) == (App.program.view)(bid)
    and Str.contains(text, "[bid pass] [hint] [cpu] [next] [help]")
    and (App.program.layout)(restored, 40, 20) == text
    and (App.program.layout)(restored, 120, 40) == text
}
