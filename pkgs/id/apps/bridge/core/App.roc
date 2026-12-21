import lib.Line
import lib.RocJson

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
    stdio_program = { init, update: |m, line| update(m, 1, line), view }
}

seat_names : List(Str)
seat_names = ["n", "e", "s", "w"]

help_text : Str
help_text = "COMMANDS: as n|e|s|w|spectator | bid <1C..7NT|pass|double|redouble> | play <card> | new <seed> | help"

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
    last_msg: "",
})

deal : Model -> Model
deal = |m| {
    hand_no = m.hand_no + 1
    deck = shuffled(m.seed, hand_no)
    hands = List.map(seq(4), |seat|
        List.map(List.keep_if(seq(52), |i| i % 4 == seat), |i| List.get(deck, i) ?? 0)
    )
    commit = sha256_hex(Str.to_utf8("bridge hand ${U64.to_str(hand_no)} ${cards_text(deck)}"))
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

shuffled : U64, U64 -> List(U64)
shuffled = |seed, hand_no| {
    state = { left: seq(52), out: [], rng: xorshift(seed * 2654435761 + hand_no * 40503 + 11) }
    result = List.fold(seq(52), state, |acc, _| {
        next = xorshift(acc.rng)
        n = List.len(acc.left)
        pick = (next / 1024) % n
        card = List.get(acc.left, pick) ?? 0
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, card), rng: next }
    })
    result.out
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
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
            else { deal({ ..m, seed: value % 1000000007, hand_no: 0 }) }
        }
        "bid" => handle_bid(m, List.first(cmd.args) ?? "")
        "play" => handle_play(m, List.first(cmd.args) ?? "")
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
                { ..next, last_msg: "AUCTION CLOSED: PASSED OUT" }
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
                { ..next, trick_cards: [], trick_players: [], tricks_taken: counts, trick_leader: winner, play_turn: winner, last_msg: "HAND COMPLETE; SCORING AND REVEAL REMAIN" }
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

replace_at : List(List(U64)), U64, List(U64) -> List(List(U64))
replace_at = |items, index, value| List.map(seq(List.len(items)), |i| if i == index { value } else { List.get(items, i) ?? [] })

increment_at : List(U64), U64 -> List(U64)
increment_at = |items, index| List.map(seq(List.len(items)), |i| (List.get(items, i) ?? 0) + if i == index { 1 } else { 0 })

trick_winner : List(U64), List(U64), U64, U64 -> U64
trick_winner = |cards, players, first_card, contract| {
    lead_suit = first_card / 13
    trump_suit = (contract - 1) % 5
    best = List.fold(seq(List.len(cards)), { index: 0, strength: 0 }, |acc, i| {
        card = List.get(cards, i) ?? 0
        suit = card / 13
        rank = card % 13
        strength = if trump_suit < 4 and suit == trump_suit { 100 + rank } else if suit == lead_suit { rank + 1 } else { 0 }
        if strength > acc.strength { { index: i, strength } } else { acc }
    })
    List.get(players, best.index) ?? 0
}

view : Model -> Str
view = |m| Str.join_with(projection(m), "\n")

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

projection : Model -> List(Str)
projection = |m| {
    own = seat_index(m.viewer)
    before_reveal = [
        "Bridge hand ${U64.to_str(m.hand_no)}",
        "viewer ${m.viewer}",
        "north: ${visible_hand(m, 0, own)}",
        "east: ${visible_hand(m, 1, own)}",
        "south: ${visible_hand(m, 2, own)}",
        "west: ${visible_hand(m, 3, own)}",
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
    List.concat(List.concat(before_reveal, reveal), [m.last_msg])
}

visible_hand : Model, U64, U64 -> Str
visible_hand = |m, seat, own| {
    hand = List.get(m.hands, seat) ?? []
    if own == seat or (m.dummy_visible and m.declarer < 4 and seat == (m.declarer + 2) % 4) {
        cards_text(hand)
    } else {
        "${U64.to_str(List.len(hand))} cards"
    }
}

auction_text : Model -> Str
auction_text = |m| {
    dealer = (m.hand_no + 3) % 4
    Str.join_with(List.map(seq(List.len(m.auction_calls)), |i| "${seat_name((dealer + i) % 4)}:${List.get(m.auction_calls, i) ?? "?"}"), " ")
}

hand_complete : Model -> Bool
hand_complete = |m| List.len(m.played_cards) >= 52

## The oracle is the same canonical preimage sealed at deal time. The deck
## stays private during play and is disclosed only after all 52 cards are played.
deck_commitment_valid : Model -> Bool
deck_commitment_valid = |m|
    m.commitment == sha256_hex(Str.to_utf8("bridge hand ${U64.to_str(m.hand_no)} ${cards_text(m.deck)}"))

records : Model -> Str
records = |m| {
    before_reveal = [
    { key: "game", value: RocJson.String("bridge") },
    { key: "hand", value: RocJson.Number(U64.to_str(m.hand_no)) },
    { key: "hand_counts", value: RocJson.Array(List.map(m.hands, |hand| RocJson.Number(U64.to_str(List.len(hand))))) },
    { key: "deck_commitment", value: RocJson.String(m.commitment) },
    { key: "auction_calls", value: RocJson.Array(List.map(m.auction_calls, |call| RocJson.String(call))) },
    { key: "contract", value: RocJson.String(if m.highest_contract == 0 { "" } else { call_text(m.highest_contract) }) },
    { key: "doubled", value: RocJson.Number(U64.to_str(m.doubled)) },
    { key: "auction_closed", value: RocJson.Bool(m.auction_closed) },
    { key: "declarer", value: RocJson.String(if m.declarer < 4 { seat_name(m.declarer) } else { "" }) },
    { key: "play_turn", value: RocJson.String(if m.auction_closed and m.highest_contract > 0 and List.len(m.played_cards) < 52 { seat_name(turn_actor(m, m.play_turn)) } else { "" }) },
    { key: "hand_complete", value: RocJson.Bool(hand_complete(m)) },
    { key: "trick_cards", value: RocJson.Array(List.map(m.trick_cards, |card| RocJson.String(card_name(card)))) },
    { key: "trick_players", value: RocJson.Array(List.map(m.trick_players, |seat| RocJson.String(seat_name(seat)))) },
    { key: "played_cards", value: RocJson.Array(List.map(m.played_cards, |card| RocJson.String(card_name(card)))) },
    { key: "played_players", value: RocJson.Array(List.map(m.played_players, |seat| RocJson.String(seat_name(seat)))) },
    { key: "tricks_taken", value: RocJson.Array(List.map(m.tricks_taken, |count| RocJson.Number(U64.to_str(count)))) },
    { key: "dummy_visible", value: RocJson.Bool(m.dummy_visible) },
    ]
    reveal = if hand_complete(m) {
        [
            { key: "revealed_deck", value: RocJson.Array(List.map(m.deck, |card| RocJson.String(card_name(card)))) },
            { key: "reveal_commitment_valid", value: RocJson.Bool(deck_commitment_valid(m)) },
        ]
    } else {
        []
    }
    encode_json_safe(RocJson.Object(List.concat(before_reveal, reveal)))
}

wants : Model -> Str
wants = |_m| "{}"

## Replay reproduces the last successful bid or play. Seat switches, help and
## rejected commands change the visible message without adding to that log.
## Only known messages can override replay. Never save raw user commands.
is_notice : Str, Str -> Bool
is_notice = |viewer, msg|
    msg == "VIEWER ${viewer}" or msg == help_text or msg == "BYE bridge"
    or List.any(seat_names, |seat| msg == "ERROR: not_your_turn ${seat}")
    or List.any([
        "invalid_viewer", "invalid_seed", "unknown_command", "auction_closed",
        "spectator_cannot_bid", "invalid_call", "bid_not_higher", "double_without_contract",
        "already_doubled", "double_same_partnership", "invalid_redouble", "hand_complete",
        "no_contract", "spectator_cannot_play", "invalid_card", "card_not_in_hand", "must_follow_suit",
    ], |reason| msg == "ERROR: ${reason}")

snapshot : Model -> Str
snapshot = |m| {
    fields = [
        { key: "v", value: RocJson.String("BRIDGE2") },
        { key: "seed", value: RocJson.Number(U64.to_str(m.seed)) },
        { key: "viewer", value: RocJson.String(m.viewer) },
        { key: "auction_calls", value: RocJson.Array(List.map(m.auction_calls, |call| RocJson.String(call))) },
        { key: "play_calls", value: RocJson.Array(List.map(m.play_calls, |call| RocJson.String(call))) },
    ]
    saved = if is_notice(m.viewer, m.last_msg) {
        List.append(fields, { key: "notice", value: RocJson.String(m.last_msg) })
    } else { fields }
    encode_json_safe(RocJson.Object(saved))
}

restore : Str -> Model
restore = |raw| {
    legacy_seed = parse_u64_or(raw, 0)
    if legacy_seed > 0 {
        init(legacy_seed)
    } else {
        match RocJson.decode(raw) {
            Err(_) => init(0)
            Ok(obj) => {
                seed = json_u64_or(obj, "seed", 1000000007)
                viewer = json_str_or(obj, "viewer", "n")
                version = json_str_or(obj, "v", "")
                if (version != "BRIDGE1" and version != "BRIDGE2") or seed >= 1000000007 or (!List.any(seat_names, |seat| seat == viewer) and viewer != "spectator") {
                    init(0)
                } else {
                    # A positive multiple of the modulus saves a zero remainder.
                    # init(0) has a different meaning: choose the default deal.
                    first = init(if seed == 0 { 1000000007 } else { seed })
                    replayed = List.fold(json_array(obj, "auction_calls"), { model: first, valid: Bool.True }, |acc, value| {
                        call = json_as_str(value)
                        acting = { ..acc.model, viewer: seat_name(acc.model.auction_turn) }
                        next = update(acting, 0, "bid ${call}")
                        { model: next, valid: acc.valid and !Str.starts_with(next.last_msg, "ERROR:") }
                    })
                    played = List.fold(json_array(obj, "play_calls"), { model: replayed.model, valid: replayed.valid }, |acc, value| {
                        command = Line.parse_line(json_as_str(value))
                        acting = { ..acc.model, viewer: List.get(command.args, 0) ?? "" }
                        next = update(acting, 0, "play ${List.get(command.args, 1) ?? ""}")
                        { model: next, valid: acc.valid and !Str.starts_with(next.last_msg, "ERROR:") }
                    })
                    notice = json_str_or(obj, "notice", "")
                    if !played.valid { init(0) }
                    else if is_notice(viewer, notice) { { ..played.model, viewer, last_msg: notice } }
                    else { { ..played.model, viewer } }
                }
            }
        }
    }
}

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

seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

parse_u64 : Str -> U64
parse_u64 = |s| parse_u64_or(s, 0)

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

## SHA-256 oracle and deterministic restore: this pins the digest implementation
## and verifies the seeded deal can be reconstructed exactly.
expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"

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
    tampered_deck = List.map(seq(52), |i| if i == 0 { (List.get(dealt.deck, i) ?? 0) + 1 } else { List.get(dealt.deck, i) ?? 0 })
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
