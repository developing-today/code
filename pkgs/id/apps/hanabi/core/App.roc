import lib.Line
import lib.RocJson
import lib.Ui

## Hanabi deal/projection foundation. Each viewer sees every other hand and
## never receives the cards in their own hand.
Model : {
    seed : U64,
    seats : U64,
    hands : List(List(U64)),
    viewer : Str,
    steps : U64,
    clue_tokens : U64,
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
    stdio_program : { init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }
    stdio_program = { init, update: |m, line| update(m, 1, line), view: stdio_view }
}

init : U64 -> Model
init = |seed| deal(seed, 2, "p0")

deal : U64, U64, Str -> Model
deal = |seed, seats, viewer| {
    hand_size = if seats <= 3 { 5 } else { 4 }
    raw_hands = List.map(seq(seats), |seat| List.map(seq(hand_size), |slot| (seat * hand_size + slot) * 17 + seed % 50))
    ## The affine permutation (multiplier 17 is coprime to 50) gives each
    ## seed a repeatable ordering without losing or duplicating physical cards.
    hands = List.map(raw_hands, |hand| List.map(hand, |card| card % 50))
    { seed: seed, seats: seats, hands: hands, viewer: viewer, steps: 0, clue_tokens: 8, last_msg: "Hanabi deal ready" }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    changed = match cmd.command {
        "as" => {
            who = arg(cmd.args, 0)
            if viewer_index(who) < model.seats or who == "spectator" {
                { ..model, viewer: who, last_msg: "VIEW ${who}" }
            } else {
                { ..model, last_msg: "ERROR: unknown viewer" }
            }
        }
        "seats" => {
            n = parse_u64_or(arg(cmd.args, 0), model.seats)
            if n >= 2 and n <= 5 { deal(model.seed, n, "p0") } else { { ..model, last_msg: "ERROR: seats must be 2..5" } }
        }
        "new" => deal(parse_u64_or(arg(cmd.args, 0), model.seed + 1), model.seats, model.viewer)
        "clue" => apply_clue(model, arg(cmd.args, 0), arg(cmd.args, 1))
        "help" => { ..model, last_msg: "Hanabi: seats 2..5; as p0..p4; clue <seat> <color|rank>; each view hides its viewer's hand" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { changed } else { { ..changed, steps: model.steps + 1 } }
}

apply_clue : Model, Str, Str -> Model
apply_clue = |model, target, clue| {
    target_index = viewer_index(target)
    if target_index >= model.seats {
        { ..model, last_msg: "ERROR: unknown clue target" }
    } else if target == model.viewer {
        { ..model, last_msg: "ERROR: clue target must be another seat" }
    } else if model.clue_tokens == 0 {
        { ..model, last_msg: "ERROR: no clue tokens remain" }
    } else {
        hand = List.get(model.hands, target_index) ?? []
        matching = List.any(hand, |card| clue_matches(card, clue))
        if matching {
            { ..model, clue_tokens: model.clue_tokens - 1, last_msg: "CLUE ${target} ${clue}" }
        } else {
            { ..model, last_msg: "ERROR: clue must name a color or rank present in the target hand" }
        }
    }
}

clue_matches : U64, Str -> Bool
clue_matches = |card, clue| {
    color = List.get(["red", "yellow", "green", "blue", "white"], card / 10) ?? "?"
    rank = card % 10
    rank_value = if rank < 3 { 1 } else if rank < 5 { 2 } else if rank < 7 { 3 } else if rank < 9 { 4 } else { 5 }
    clue == color or clue == U64.to_str(rank_value)
}

viewer_index : Str -> U64
viewer_index = |viewer| {
    bytes = Str.to_utf8(viewer)
    prefix = List.get(bytes, 0) ?? 0
    if prefix == 112 { parse_u64_or(bytes_to_str(List.drop_first(bytes, 1)), 99) } else { 99 }
}

projection : Model, Str -> List(Str)
projection = |model, viewer| List.map(seq(model.seats), |seat| {
    name = "p${U64.to_str(seat)}"
    hand = List.get(model.hands, seat) ?? []
    if name == viewer or viewer == "spectator" { "${name} hand: [hidden] (${U64.to_str(List.len(hand))} cards)" }
    else { "${name} hand: ${Str.join_with(List.map(hand, card_name), " ")}" }
})

view : Model -> Str
view = |model| Str.join_with(List.concat(["HANABI viewer=${model.viewer} clues=${U64.to_str(model.clue_tokens)}", model.last_msg], projection(model, model.viewer)), "\n")

stdio_view : Model -> Str
stdio_view = view

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| Ui.render_json(Ui.doc("Hanabi", Ui.document([
    Ui.page("Hanabi", [Ui.heading(1, "Hanabi"), Ui.alert("info", model.last_msg), Ui.panel("Table", List.map(projection(model, model.viewer), Ui.item_text))]),
]), []))

records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("hanabi") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "seats", value: RocJson.Number(U64.to_str(model.seats)) },
    { key: "hand_sizes", value: RocJson.Array(List.map(model.hands, |h| RocJson.Number(U64.to_str(List.len(h))))) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "clue_tokens", value: RocJson.Number(U64.to_str(model.clue_tokens)) },
]))

wants : Model -> Str
wants = |_model| ""

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
    { key: "seats", value: RocJson.Number(U64.to_str(model.seats)) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "clue_tokens", value: RocJson.Number(U64.to_str(model.clue_tokens)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) => {
        seed = json_u64_or(obj, "seed", 0)
        seats = json_u64_or(obj, "seats", 2)
        viewer = json_str_or(obj, "viewer", "p0")
        base = if seats >= 2 and seats <= 5 { deal(seed, seats, if viewer_index(viewer) < seats or viewer == "spectator" { viewer } else { "p0" }) } else { init(0) }
        { ..base, steps: json_u64_or(obj, "steps", 0), clue_tokens: min_u64(json_u64_or(obj, "clue_tokens", 8), 8), last_msg: json_str_or(obj, "last_msg", "Hanabi restored") }
    }
}

min_u64 : U64, U64 -> U64
min_u64 = |left, right| if left < right { left } else { right }

card_name : U64 -> Str
card_name = |card| {
    color = ["red", "yellow", "green", "blue", "white"]
    rank = card % 10
    value = if rank < 3 { 1 } else if rank < 5 { 2 } else if rank < 7 { 3 } else if rank < 9 { 4 } else { 5 }
    "${List.get(color, card / 10) ?? "?"}-${U64.to_str(value)}"
}

arg : List(Str), U64 -> Str
arg = |args, index| List.get(args, index) ?? ""

seq : U64 -> List(U64)
seq = |count| seq_into([], count)

seq_into : List(U64), U64 -> List(U64)
seq_into = |items, count| {
    next = List.len(items)
    if next >= count { items } else { seq_into(List.append(items, next), count) }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, byte| {
        if acc.ok and byte >= 48 and byte <= 57 and List.len(bytes) <= 12 { { ok: Bool.True, value: acc.value * 10 + (byte - 48).to_u64() } }
        else { { ok: Bool.False, value: 0 } }
    })
    if List.is_empty(bytes) or !parsed.ok { fallback } else { parsed.value }
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => "" }

encode_json_safe : RocJson -> Str
encode_json_safe = |value| match RocJson.encode(value) { Ok(text) => text Err(_) => "{}" }

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(value) => match RocJson.as_string(value) { Ok(text) => text Err(_) => fallback }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(value) => match RocJson.as_number(value) { Ok(text) => parse_u64_or(text, fallback) Err(_) => fallback }
    Err(_) => fallback
}

expect List.len(deal(42, 2, "p0").hands) == 2
expect List.all(deal(42, 2, "p0").hands, |hand| List.len(hand) == 5)
expect List.all(seq(5), |n| List.len(deal(42, n + 1, "p0").hands) == n + 1)
expect projection(deal(42, 2, "p0"), "p0") == ["p0 hand: [hidden] (5 cards)", "p1 hand: ${Str.join_with(List.map(List.get(deal(42, 2, "p0").hands, 1) ?? [], card_name), " ")}"]
expect projection(deal(42, 2, "p0"), "p1") == ["p0 hand: ${Str.join_with(List.map(List.get(deal(42, 2, "p0").hands, 0) ?? [], card_name), " ")}", "p1 hand: [hidden] (5 cards)"]
expect projection(deal(42, 2, "spectator"), "spectator") == ["p0 hand: [hidden] (5 cards)", "p1 hand: [hidden] (5 cards)"]
expect deal(42, 2, "p0").hands == deal(42, 2, "p0").hands
expect deal(42, 2, "p0").hands != deal(43, 2, "p0").hands
expect viewer_index("p1") == 1
expect clue_matches(27, "green")
## Oracle: clue legality invariant — a clue must identify at least one matching
## card in another player's hand and cannot reveal the viewer's own hand.
expect (update(deal(42, 2, "p0"), 1, "clue p1 green")).last_msg == "CLUE p1 green"
expect (update(deal(42, 2, "p0"), 1, "clue p1 purple")).last_msg == "ERROR: clue must name a color or rank present in the target hand"
expect (update(deal(42, 2, "p0"), 1, "clue p0 red")).last_msg == "ERROR: clue target must be another seat"
expect (update(deal(42, 2, "p0"), 1, "clue p1 green")).clue_tokens == 7
expect restore(snapshot(update(deal(42, 2, "p0"), 1, "clue p1 green"))).clue_tokens == 7
expect projection(restore(snapshot(deal(42, 5, "p3"))), "p3") == projection(deal(42, 5, "p3"), "p3")
cards_five_seats = List.fold(deal(42, 5, "p0").hands, [], |all, hand| List.concat(all, hand))
expect List.all(cards_five_seats, |card| card < 50 and List.count_if(cards_five_seats, |other| other == card) == 1)
expect !Str.contains(records(deal(42, 2, "p0")), "red-")
