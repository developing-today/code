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
        "help" => { ..m, last_msg: "COMMANDS: as n|e|s|w|spectator | bid <1C..7NT|pass|double|redouble> | new <seed> | help" }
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
                { ..next, last_msg: "AUCTION CLOSED: CONTRACT ${call_text(m.highest_contract)}${if m.doubled == 1 { " X" } else if m.doubled == 2 { " XX" } else { "" }}" }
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

view : Model -> Str
view = |m| Str.join_with(projection(m), "\n")

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

projection : Model -> List(Str)
projection = |m| {
    own = seat_index(m.viewer)
    [
        "Bridge hand ${U64.to_str(m.hand_no)}",
        "viewer ${m.viewer}",
        "north: ${if own == 0 { cards_text(List.get(m.hands, 0) ?? []) } else { "13 cards" }}",
        "east: ${if own == 1 { cards_text(List.get(m.hands, 1) ?? []) } else { "13 cards" }}",
        "south: ${if own == 2 { cards_text(List.get(m.hands, 2) ?? []) } else { "13 cards" }}",
        "west: ${if own == 3 { cards_text(List.get(m.hands, 3) ?? []) } else { "13 cards" }}",
        "auction: ${auction_text(m)}",
        "auction turn: ${seat_name(m.auction_turn)}",
        "deck commitment ${m.commitment}",
        m.last_msg,
    ]
}

auction_text : Model -> Str
auction_text = |m| {
    dealer = (m.hand_no + 3) % 4
    Str.join_with(List.map(seq(List.len(m.auction_calls)), |i| "${seat_name((dealer + i) % 4)}:${List.get(m.auction_calls, i) ?? "?"}"), " ")
}

records : Model -> Str
records = |m| encode_json_safe(RocJson.Object([
    { key: "game", value: RocJson.String("bridge") },
    { key: "hand", value: RocJson.Number(U64.to_str(m.hand_no)) },
    { key: "hand_counts", value: RocJson.Array([RocJson.Number("13"), RocJson.Number("13"), RocJson.Number("13"), RocJson.Number("13")]) },
    { key: "deck_commitment", value: RocJson.String(m.commitment) },
    { key: "auction_calls", value: RocJson.Array(List.map(m.auction_calls, |call| RocJson.String(call))) },
    { key: "contract", value: RocJson.String(if m.highest_contract == 0 { "" } else { call_text(m.highest_contract) }) },
    { key: "doubled", value: RocJson.Number(U64.to_str(m.doubled)) },
    { key: "auction_closed", value: RocJson.Bool(m.auction_closed) },
]))

wants : Model -> Str
wants = |_m| "{}"

snapshot : Model -> Str
snapshot = |m| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("BRIDGE1") },
    { key: "seed", value: RocJson.Number(U64.to_str(m.seed)) },
    { key: "viewer", value: RocJson.String(m.viewer) },
    { key: "auction_calls", value: RocJson.Array(List.map(m.auction_calls, |call| RocJson.String(call))) },
]))

restore : Str -> Model
restore = |raw| {
    legacy_seed = parse_u64_or(raw, 0)
    if legacy_seed > 0 {
        init(legacy_seed)
    } else {
        match RocJson.decode(raw) {
            Err(_) => init(0)
            Ok(obj) => {
                seed = json_u64_or(obj, "seed", 0)
                viewer = json_str_or(obj, "viewer", "n")
                if json_str_or(obj, "v", "") != "BRIDGE1" or seed == 0 or seed >= 1000000007 or (!List.any(seat_names, |seat| seat == viewer) and viewer != "spectator") {
                    init(0)
                } else {
                    replayed = List.fold(json_array(obj, "auction_calls"), { model: init(seed), valid: Bool.True }, |acc, value| {
                        call = json_as_str(value)
                        acting = { ..acc.model, viewer: seat_name(acc.model.auction_turn) }
                        next = update(acting, 0, "bid ${call}")
                        { model: next, valid: acc.valid and !Str.starts_with(next.last_msg, "ERROR:") }
                    })
                    if replayed.valid { { ..replayed.model, viewer: viewer } } else { init(0) }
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

