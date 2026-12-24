import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText

## Local-first flashcards with portable deck content and private progress.
## The scheduler is an explicit-day Leitner box model with fixed intervals.

AnswerMode := [ReferenceOnly, RetainedCopy]
SourceRelation : { source_id : Str, revision_id : Str, provenance_id : Str, sha256 : Str, selector_exact_sha256 : Str, selector_prefix_sha256 : Str, selector_suffix_sha256 : Str }
Card : { id : Str, front : Str, back : Str, answer_mode : AnswerMode, source_relation : [None, Some(SourceRelation)] }
Review : { card_id : Str, box : U64, due_day : U64, interval : U64 }
Progress : { day : U64, reviews : List(Review) }

Model : {
    cards : List(Card),
    reviews : List(Review),
    day : U64,
    selected : U64,
    revealed : Bool,
    next_id : U64,
    front_input : Str,
    back_input : Str,
    import_input : Str,
    progress_input : Str,
    steps : U64,
    last_msg : Str,
}

max_cards : U64
max_cards = 100.U64
max_text_bytes : U64
max_text_bytes = 2048.U64
max_day : U64
max_day = 365000.U64
max_box : U64
max_box = 5.U64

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
    stdio_program = { init, update: |m, line| update(m, 1, line), view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    cards: [],
    reviews: [],
    day: 0,
    selected: 0,
    revealed: Bool.False,
    next_id: 1,
    front_input: "",
    back_input: "",
    import_input: "",
    progress_input: "",
    steps: 0,
    last_msg: "READY study day=0 cards=0",
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    base = { ..model, steps: model.steps + 1 }
    if pid == 0 {
        base
    } else {
        match RocJson.decode(raw) {
            Ok(doc) => apply_json_event(base, doc)
            Err(_) => update_line(base, raw)
        }
    }
}

apply_json_event : Model, RocJson -> Model
apply_json_event = |model, doc| {
    action = json_str_or(doc, "action_id", "")
    kind = json_str_or(doc, "kind", "")
    values = json_value_or(doc, "values")
    if action == "add_card" or kind == "add_card" {
        front = json_str_or(values, "front", "")
        back = json_str_or(values, "back", "")
        add_card({ ..model, front_input: front, back_input: back }, front, back)
    } else if action == "import_deck" or kind == "import_deck" {
        raw = json_str_or(values, "deck", "")
        import_deck(model, raw)
    } else if action == "restore_progress" or kind == "restore_progress" {
        raw = json_str_or(values, "progress", "")
        restore_progress(model, raw)
    } else if action == "next" or action == "show" or action == "remember" or action == "miss" or action == "deck" or action == "progress" {
        update_line(model, action)
    } else {
        model
    }
}

update_line : Model, Str -> Model
update_line = |model, raw| {
    parsed = Line.parse_line(raw)
    cmd = parsed.command
    rest = tail_after_first_space(parsed.raw)
    base = model
    if cmd == "add" {
        pair = split_front_back(rest)
        if pair.ok {
            add_card(base, pair.front, pair.back)
        } else {
            { ..base, last_msg: "ERR usage: add <front> | <back>" }
        }
    } else if cmd == "show" or cmd == "reveal" {
        match selected_card(model) {
            None => { ..base, last_msg: "ERR no_cards" }
            Some(card) => if has_answer(card) {
                next = !model.revealed
                { ..base, revealed: next, last_msg: if next { "ANSWER_REVEALED" } else { "ANSWER_HIDDEN" } }
            } else {
                unavailable(base)
            }
        }
    } else if cmd == "remember" {
        grade(base, Bool.True)
    } else if cmd == "miss" {
        grade(base, Bool.False)
    } else if cmd == "day" {
        requested = parse_u64_or(rest, model.day)
        clamped = if requested > max_day { max_day } else { requested }
        next_day = if clamped < model.day { model.day } else { clamped }
        { ..base, day: next_day, last_msg: "DAY ${U64.to_str(next_day)}" }
    } else if cmd == "next" {
        due = due_count(model.cards, model.reviews, model.day)
        if List.len(model.cards) == 0 {
            { ..base, last_msg: "NO_CARDS" }
        } else if due == 0 {
            { ..base, last_msg: "NO_DUE day=${U64.to_str(model.day)}" }
        } else {
            index = first_due_index(model.cards, model.reviews, model.day, 0, Bool.True)
            if index == List.len(model.cards) {
                first = first_due_index(model.cards, model.reviews, model.day, 0, Bool.False)
                unavailable({ ..base, selected: first })
            } else {
                { ..base, selected: index, revealed: Bool.False, last_msg: "NEXT due=${U64.to_str(due)}" }
            }
        }
    } else if cmd == "deck" {
        { ..base, last_msg: "DECK_JSON ${deck_export(model.cards)}" }
    } else if cmd == "import" {
        import_deck(base, rest)
    } else if cmd == "progress" {
        { ..base, last_msg: "PROGRESS_JSON ${progress_export(model.day, model.reviews)}" }
    } else if cmd == "restore" {
        restore_progress(base, rest)
    } else if cmd == "status" {
        { ..base, last_msg: status_line(model) }
    } else if cmd == "help" {
        { ..base, last_msg: "COMMANDS add <front> | <back> | show | remember | miss | next | day <n> | deck | import <json> | progress | restore <json> | status | quit" }
    } else if cmd == "quit" {
        { ..base, last_msg: "BYE" }
    } else if cmd == "" {
        model
    } else {
        { ..base, last_msg: "ERR unknown_command" }
    }
}

add_card : Model, Str, Str -> Model
add_card = |model, front, back| {
    if List.len(model.cards) >= max_cards {
        { ..model, last_msg: "ERR deck_limit" }
    } else if front == "" or back == "" or text_bytes(front) > max_text_bytes or text_bytes(back) > max_text_bytes {
        { ..model, last_msg: "ERR card_text" }
    } else {
        chosen = fresh_id(model.cards, model.next_id)
        card = { id: chosen.id, front: front, back: back, answer_mode: RetainedCopy, source_relation: None }
        review = { card_id: chosen.id, box: 0, due_day: model.day, interval: 0 }
        cards = List.append(model.cards, card)
        reviews = List.append(model.reviews, review)
        if deck_fits(cards) {
            { ..model, cards: cards, reviews: reviews, selected: List.len(cards) - 1, revealed: Bool.False, next_id: chosen.next, front_input: "", back_input: "", last_msg: "ADDED ${chosen.id} due=${U64.to_str(model.day)}" }
        } else {
            { ..model, last_msg: "ERR deck_size" }
        }
    }
}

## Bound the serialized content and every possible future grade before accepting
## a deck. The shared JSON codec permits 64 KiB per document. Reserve 16 KiB
## for the selected card, exchange status and other host record fields.
deck_fits : List(Card) -> Bool
deck_fits = |cards| {
    deck = deck_export(cards)
    worst_reviews = List.map(cards, |card| { card_id: card.id, box: max_box, due_day: max_day, interval: 14 })
    progress = progress_export(max_day, worst_reviews)
    if deck == "{}" or progress == "{}" { Bool.False } else {
        match RocJson.encode(RocJson.Array([RocJson.String(deck), RocJson.String(progress)])) {
            Ok(wire) => text_bytes(wire) <= 49152
            Err(_) => Bool.False
        }
    }
}

fresh_id : List(Card), U64 -> { id : Str, next : U64 }
fresh_id = |cards, candidate| {
    id = "card-${U64.to_str(candidate)}"
    if List.any(cards, |card| card.id == id) {
        fresh_id(cards, candidate + 1)
    } else {
        { id: id, next: candidate + 1 }
    }
}

## Only an explicitly retained answer is available to the offline guest.
## A citation records identity but cannot authorize a read.
has_answer : Card -> Bool
has_answer = |card| match card.answer_mode {
    ReferenceOnly => Bool.False
    RetainedCopy => Bool.True
}

unavailable : Model -> Model
unavailable = |model| { ..model, revealed: Bool.False, last_msg: "ERR source_unavailable" }

grade : Model, Bool -> Model
grade = |model, remembered| {
    match selected_card(model) {
        None => { ..model, last_msg: "ERR no_cards" }
        Some(card) => if !has_answer(card) {
            unavailable(model)
        } else if !model.revealed {
            { ..model, last_msg: "ERR reveal_first" }
        } else if review_for(model.reviews, card.id).due_day > model.day {
            { ..model, last_msg: "ERR card_not_due" }
        } else {
            old = review_for(model.reviews, card.id)
            new_box = if remembered {
                if old.box >= max_box { max_box } else { old.box + 1 }
            } else {
                0
            }
            interval = if remembered { interval_for_box(new_box) } else { 1 }
            due = add_day_bounded(model.day, interval)
            changed = { card_id: card.id, box: new_box, due_day: due, interval: interval }
            reviews = put_review(model.reviews, changed)
            msg = if remembered { "REMEMBERED box=${U64.to_str(new_box)} interval=${U64.to_str(interval)} due=${U64.to_str(due)}" } else { "MISSED box=0 interval=1 due=${U64.to_str(due)}" }
            { ..model, reviews: reviews, revealed: Bool.False, last_msg: msg }
        }
    }
}

interval_for_box : U64 -> U64
interval_for_box = |box| {
    if box <= 1 { 1 } else if box == 2 { 2 } else if box == 3 { 4 } else if box == 4 { 7 } else { 14 }
}

add_day_bounded : U64, U64 -> U64
add_day_bounded = |day, interval| if day >= max_day - interval { max_day } else { day + interval }

put_review : List(Review), Review -> List(Review)
put_review = |reviews, changed| {
    if List.any(reviews, |r| r.card_id == changed.card_id) {
        List.map(reviews, |r| if r.card_id == changed.card_id { changed } else { r })
    } else {
        List.append(reviews, changed)
    }
}

review_for : List(Review), Str -> Review
review_for = |reviews, card_id| find_review(reviews, card_id, 0)

find_review : List(Review), Str, U64 -> Review
find_review = |reviews, card_id, idx| {
    if idx >= List.len(reviews) {
        { card_id: card_id, box: 0, due_day: 0, interval: 0 }
    } else {
        item = List.get(reviews, idx) ?? { card_id: "", box: 0, due_day: 0, interval: 0 }
        if item.card_id == card_id { item } else { find_review(reviews, card_id, idx + 1) }
    }
}

selected_card : Model -> [None, Some(Card)]
selected_card = |model| {
    if model.selected >= List.len(model.cards) {
        None
    } else {
        match List.get(model.cards, model.selected) {
            Ok(card) => Some(card)
            Err(_) => None
        }
    }
}

## Return the deck length when there is no match. Next may skip a blocked
## reference without moving its due date or modifying the imported order.
first_due_index : List(Card), List(Review), U64, U64, Bool -> U64
first_due_index = |cards, reviews, day, idx, require_answer| match List.get(cards, idx) {
    Err(_) => List.len(cards)
    Ok(card) => if (!require_answer or has_answer(card)) and review_for(reviews, card.id).due_day <= day {
        idx
    } else {
        first_due_index(cards, reviews, day, idx + 1, require_answer)
    }
}

due_count : List(Card), List(Review), U64 -> U64
due_count = |cards, reviews, day| List.len(List.keep_if(cards, |card| review_for(reviews, card.id).due_day <= day))

import_deck : Model, Str -> Model
import_deck = |model, raw| match decode_deck(raw) {
    Err(reason) => { ..model, last_msg: "ERR import_${reason}" }
    Ok(cards) => {
        kept_reviews = List.keep_if(model.reviews, |r| List.any(cards, |card| card.id == r.card_id and List.any(model.cards, |previous| previous == card)))
        first = first_due_index(cards, kept_reviews, model.day, 0, Bool.False)
        selected = if first == List.len(cards) { 0 } else { first }
        { ..model, cards: cards, reviews: kept_reviews, selected: selected, revealed: Bool.False, import_input: "", last_msg: "IMPORTED cards=${U64.to_str(List.len(cards))}" }
    }
}

decode_deck = |raw| match RocJson.decode(raw) {
    Err(_) => Err("invalid_json")
    Ok(doc) => {
        version = json_u64_or(doc, "v", 0)
        if version != 1 and version != 2 {
            Err("version")
        } else if !json_has_exact_fields(doc, ["v", "cards"], []) {
            Err("deck_fields")
        } else {
            match RocJson.get(doc, "cards") {
                Err(_) => Err("cards_missing")
                Ok(value) => match RocJson.as_array(value) {
                    Err(_) => Err("cards_type")
                    Ok(items) => if List.len(items) > max_cards {
                        Err("deck_limit")
                    } else {
                        parse_cards(items, 0, [], version)
                    }
                }
            }
        }
    }
}

parse_cards : List(RocJson), U64, List(Card), U64 -> [Ok(List(Card)), Err(Str)]
parse_cards = |items, idx, acc, version| {
    if idx >= List.len(items) {
        if deck_fits(acc) { Ok(acc) } else { Err("deck_size") }
    } else {
        item = List.get(items, idx) ?? RocJson.Null
        match parse_card(item, version) {
            Err(reason) => Err(reason)
            Ok(card) => if List.any(acc, |previous| previous.id == card.id) {
                Err("duplicate_id")
            } else {
                parse_cards(items, idx + 1, List.append(acc, card), version)
            }
        }
    }
}

parse_card : RocJson, U64 -> [Ok(Card), Err(Str)]
parse_card = |item, version| {
    id = json_str_or(item, "id", "")
    front = json_str_or(item, "front", "")
    back = json_str_or(item, "back", "")
    if version == 1 {
        if !json_has_exact_fields(item, ["id", "front", "back"], []) {
            Err("card_fields")
        } else if id == "" or front == "" or back == "" or text_bytes(id) > 128 or text_bytes(front) > max_text_bytes or text_bytes(back) > max_text_bytes {
            Err("card_fields")
        } else {
            Ok({ id: id, front: front, back: back, answer_mode: RetainedCopy, source_relation: None })
        }
    } else {
        has_mode = match RocJson.get(item, "answer_mode") { Ok(_) => Bool.True, Err(_) => Bool.False }
        has_relation = match RocJson.get(item, "source_relation") { Ok(_) => Bool.True, Err(_) => Bool.False }
        has_back = match RocJson.get(item, "back") { Ok(_) => Bool.True, Err(_) => Bool.False }
        mode = json_str_or(item, "answer_mode", "reference-only")
        fields_ok = if mode == "reference-only" {
            has_relation and !has_back and json_has_exact_fields(item, ["id", "front", "source_relation"], ["answer_mode"])
        } else if mode == "retained-copy" {
            has_mode and has_back and json_has_exact_fields(item, ["id", "front", "answer_mode", "back"], ["source_relation"])
        } else {
            Bool.False
        }
        relation = if has_relation { parse_source_relation(json_value_or(item, "source_relation")) } else { Ok(None) }
        if !fields_ok or id == "" or front == "" or text_bytes(id) > 128 or text_bytes(front) > max_text_bytes {
            Err("card_fields")
        } else if mode == "retained-copy" and (back == "" or text_bytes(back) > max_text_bytes) {
            Err("card_fields")
        } else {
            match relation {
                Err(reason) => Err(reason)
                Ok(source_relation) => Ok({
                    id: id,
                    front: front,
                    back: if mode == "retained-copy" { back } else { "" },
                    answer_mode: if mode == "reference-only" { ReferenceOnly } else { RetainedCopy },
                    source_relation: source_relation,
                })
            }
        }
    }
}

parse_source_relation : RocJson -> [Ok([None, Some(SourceRelation)]), Err(Str)]
parse_source_relation = |value| {
    source = json_value_or(value, "source")
    selector = json_value_or(value, "selector")
    if !json_has_exact_fields(value, ["format", "citation_format", "source", "provenance_id", "sha256", "selector"], [])
        or json_str_or(value, "format", "") != "id.study-source-relation.v1"
        or json_str_or(value, "citation_format", "") != "id.atlas-quote.v1"
        or !json_has_exact_fields(source, ["source_id", "revision_id"], [])
        or !json_has_exact_fields(selector, ["type", "exact_sha256"], ["prefix_sha256", "suffix_sha256"])
        or json_str_or(selector, "type", "") != "TextQuoteSelector"
    {
        Err("source_relation_fields")
    } else {
        source_id = json_str_or(source, "source_id", "")
        revision_id = json_str_or(source, "revision_id", "")
        provenance_id = json_str_or(value, "provenance_id", "")
        sha256 = json_str_or(value, "sha256", "")
        exact_hash = json_str_or(selector, "exact_sha256", "")
        prefix_hash = json_str_or(selector, "prefix_sha256", "")
        suffix_hash = json_str_or(selector, "suffix_sha256", "")
        if !bounded_nonempty(source_id, 1024) or !bounded_nonempty(revision_id, 1024) or !bounded_nonempty(provenance_id, 1024)
            or !valid_sha256(sha256) or !valid_sha256(exact_hash)
            or (prefix_hash != "" and !valid_sha256(prefix_hash)) or (suffix_hash != "" and !valid_sha256(suffix_hash))
        {
            Err("source_relation_fields")
        } else {
            Ok(Some({ source_id: source_id, revision_id: revision_id, provenance_id: provenance_id, sha256: sha256,
                selector_exact_sha256: exact_hash, selector_prefix_sha256: prefix_hash, selector_suffix_sha256: suffix_hash }))
        }
    }
}

restore_progress : Model, Str -> Model
restore_progress = |model, raw| match decode_progress(raw) {
    Err(reason) => { ..model, last_msg: "ERR restore_${reason}" }
    Ok(progress) => if List.all(progress.reviews, |r| List.any(model.cards, |c| c.id == r.card_id)) {
        { ..model, day: progress.day, reviews: progress.reviews, selected: 0, revealed: Bool.False, progress_input: "", last_msg: "RESTORED day=${U64.to_str(progress.day)} reviews=${U64.to_str(List.len(progress.reviews))}" }
    } else {
        { ..model, last_msg: "ERR restore_unknown_card" }
    }
}

decode_progress = |raw| match RocJson.decode(raw) {
    Err(_) => Err("invalid_json")
    Ok(doc) => {
        day = json_u64_or(doc, "day", max_day + 1.U64)
        if json_u64_or(doc, "v", 0) != 1 {
            Err("version")
        } else if day > max_day {
            Err("day")
        } else {
            match RocJson.get(doc, "reviews") {
                Err(_) => Err("reviews_missing")
                Ok(value) => match RocJson.as_array(value) {
                    Err(_) => Err("reviews_type")
                    Ok(items) => if List.len(items) > max_cards {
                        Err("review_limit")
                    } else {
                        match parse_reviews(items, 0, []) {
                            Err(reason) => Err(reason)
                            Ok(reviews) => Ok({ day: day, reviews: reviews })
                        }
                    }
                }
            }
        }
    }
}

parse_reviews = |items, idx, acc| {
    if idx >= List.len(items) {
        Ok(acc)
    } else {
        item = List.get(items, idx) ?? RocJson.Null
        card_id = json_str_or(item, "card_id", "")
        box = json_u64_or(item, "box", max_box + 1.U64)
        due = json_u64_or(item, "due_day", max_day + 1.U64)
        interval = json_u64_or(item, "interval", 15)
        if card_id == "" or text_bytes(card_id) > 128.U64 or box > max_box or due > max_day or interval > 14.U64 {
            Err("review_fields")
        } else if List.any(acc, |r| r.card_id == card_id) {
            Err("duplicate_review")
        } else {
            review = { card_id: card_id, box: box, due_day: due, interval: interval }
            parse_reviews(items, idx + 1, List.append(acc, review))
        }
    }
}

json_has_exact_fields : RocJson, List(Str), List(Str) -> Bool
json_has_exact_fields = |value, required, optional| match RocJson.as_object(value) {
    Err(_) => Bool.False
    Ok(fields) => {
        allowed = List.concat(required, optional)
        List.len(fields) >= List.len(required) and List.len(fields) <= List.len(allowed)
            and List.all(required, |key| json_field_count(fields, key) == 1)
            and List.all(fields, |field| json_field_count(fields, field.key) == 1 and List.any(allowed, |key| key == field.key))
    }
}

json_field_count : List({ key : Str, value : RocJson }), Str -> U64
json_field_count = |fields, key| List.len(List.keep_if(fields, |field| field.key == key))

bounded_nonempty : Str, U64 -> Bool
bounded_nonempty = |text, limit| text != "" and text_bytes(text) <= limit

valid_sha256 : Str -> Bool
valid_sha256 = |text| {
    bytes = Str.to_utf8(text)
    List.len(bytes) == 64 and List.all(bytes, |byte| (byte >= 48 and byte <= 57) or (byte >= 97 and byte <= 102))
}

source_relation_json : SourceRelation -> RocJson
source_relation_json = |relation| RocJson.Object([
    { key: "format", value: RocJson.String("id.study-source-relation.v1") },
    { key: "citation_format", value: RocJson.String("id.atlas-quote.v1") },
    { key: "source", value: RocJson.Object([
        { key: "source_id", value: RocJson.String(relation.source_id) },
        { key: "revision_id", value: RocJson.String(relation.revision_id) },
    ]) },
    { key: "provenance_id", value: RocJson.String(relation.provenance_id) },
    { key: "sha256", value: RocJson.String(relation.sha256) },
    { key: "selector", value: RocJson.Object(List.concat(
        [
            { key: "type", value: RocJson.String("TextQuoteSelector") },
            { key: "exact_sha256", value: RocJson.String(relation.selector_exact_sha256) },
        ],
        List.concat(
            if relation.selector_prefix_sha256 == "" { [] } else { [{ key: "prefix_sha256", value: RocJson.String(relation.selector_prefix_sha256) }] },
            if relation.selector_suffix_sha256 == "" { [] } else { [{ key: "suffix_sha256", value: RocJson.String(relation.selector_suffix_sha256) }] },
        ),
    )) },
])

deck_card_json : Card -> RocJson
deck_card_json = |card| {
    is_reference_only = match card.answer_mode { ReferenceOnly => Bool.True, RetainedCopy => Bool.False }
    base = [
        { key: "id", value: RocJson.String(card.id) },
        { key: "front", value: RocJson.String(card.front) },
        { key: "answer_mode", value: RocJson.String(if is_reference_only { "reference-only" } else { "retained-copy" }) },
    ]
    fields = if is_reference_only {
        List.concat(base, match card.source_relation {
            None => []
            Some(relation) => [{ key: "source_relation", value: source_relation_json(relation) }]
        })
    } else {
        List.concat(
            List.concat(base, [{ key: "back", value: RocJson.String(card.back) }]),
            match card.source_relation {
                None => []
                Some(relation) => [{ key: "source_relation", value: source_relation_json(relation) }]
            },
        )
    }
    RocJson.Object(fields)
}

deck_export : List(Card) -> Str
deck_export = |cards| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.Number("2") },
    { key: "cards", value: RocJson.Array(List.map(cards, deck_card_json)) },
]))

progress_export : U64, List(Review) -> Str
progress_export = |day, reviews| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "day", value: RocJson.Number(U64.to_str(day)) },
    { key: "reviews", value: RocJson.Array(List.map(reviews, |r| RocJson.Object([
        { key: "card_id", value: RocJson.String(r.card_id) },
        { key: "box", value: RocJson.Number(U64.to_str(r.box)) },
        { key: "due_day", value: RocJson.Number(U64.to_str(r.due_day)) },
        { key: "interval", value: RocJson.Number(U64.to_str(r.interval)) },
    ]))) },
]))

## Host-level restart is private and must keep the author's deck. The
## public deck and the portable grades remain independently shareable.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "session", value: RocJson.Number("1") },
    { key: "deck", value: RocJson.String(deck_export(model.cards)) },
    { key: "progress", value: RocJson.String(progress_export(model.day, model.reviews)) },
    { key: "selected", value: RocJson.Number(U64.to_str(model.selected)) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
    # The status line is published in records, so a checkpoint keeps it.
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

restore : Str -> Model
restore = |raw| {
    fresh = init(0)
    match RocJson.decode(raw) {
        Err(_) => fresh
        Ok(doc) => if json_u64_or(doc, "session", 0) != 1 {
            fresh
        } else {
            match decode_deck(json_str_or(doc, "deck", "")) {
                Err(_) => fresh
                Ok(cards) => match decode_progress(json_str_or(doc, "progress", "")) {
                    Err(_) => fresh
                    Ok(progress) => {
                        selected = json_u64_or(doc, "selected", 0)
                        revealed = match RocJson.get(doc, "revealed") {
                            Ok(value) => match RocJson.as_bool(value) {
                                Ok(flag) => flag
                                Err(_) => Bool.False
                            }
                            Err(_) => Bool.False
                        }
                        can_show = match List.get(cards, selected) {
                            Ok(card) => has_answer(card)
                            Err(_) => Bool.False
                        }
                        valid = List.all(progress.reviews, |r| List.any(cards, |c| c.id == r.card_id))
                        if !valid or selected > List.len(cards) {
                            fresh
                        } else {
                            { ..fresh, cards: cards, reviews: progress.reviews, day: progress.day,
                                selected: selected, revealed: revealed and can_show, next_id: 1, last_msg: json_str_or(doc, "last_msg", "RESUMED study") }
                        }
                    }
                }
            }
        }
    }
}

records : Model -> Str
records = |model| {
    selected = selected_card(model)
    card_fields = match selected {
        None => [
            { key: "card_id", value: RocJson.Null },
            { key: "front", value: RocJson.String("") },
            { key: "answer", value: RocJson.String("") },
            { key: "box", value: RocJson.Number("0") },
            { key: "due_day", value: RocJson.Number("0") },
        ]
        Some(card) => [
            { key: "card_id", value: RocJson.String(card.id) },
            { key: "front", value: RocJson.String(card.front) },
            { key: "answer", value: RocJson.String(if model.revealed { card.back } else { "" }) },
            { key: "box", value: RocJson.Number(U64.to_str(review_for(model.reviews, card.id).box)) },
            { key: "due_day", value: RocJson.Number(U64.to_str(review_for(model.reviews, card.id).due_day)) },
        ]
    }
    encode_json_safe(RocJson.Object(List.concat(
        [
            { key: "app_id", value: RocJson.String("study") },
            { key: "day", value: RocJson.Number(U64.to_str(model.day)) },
            { key: "revealed", value: RocJson.Bool(model.revealed) },
            { key: "cards", value: RocJson.Number(U64.to_str(List.len(model.cards))) },
            { key: "due_today", value: RocJson.Number(U64.to_str(due_count(model.cards, model.reviews, model.day))) },
            { key: "deck_export", value: RocJson.String(deck_export(model.cards)) },
            { key: "progress_export", value: RocJson.String(progress_export(model.day, model.reviews)) },
            { key: "import_input", value: RocJson.String(model.import_input) },
            { key: "progress_input", value: RocJson.String(model.progress_input) },
            { key: "last_msg", value: RocJson.String(if Str.starts_with(model.last_msg, "DECK_JSON ") { "DECK_READY" } else if Str.starts_with(model.last_msg, "PROGRESS_JSON ") { "PROGRESS_READY" } else { model.last_msg }) },
        ],
        card_fields,
    )))
}

view : Model -> Str
view = |model| render_semantic(model)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| render_semantic(model)

render_semantic : Model -> Str
render_semantic = |model| {
    card_panel = match selected_card(model) {
        None => Ui.card("Study Card", [Ui.text("Add a card with: add prompt | answer")])
        Some(card) => Ui.card("Card ${U64.to_str(model.selected + 1)} of ${U64.to_str(List.len(model.cards))}", [
            Ui.heading(2.U8, "Prompt"),
            Ui.text(card.front),
            Ui.heading(2.U8, "Answer"),
            Ui.text(if !has_answer(card) { "Source unavailable. Use Next Due Card to review saved answers." } else if model.revealed { card.back } else { "Reveal to see the answer" }),
            Ui.text("Box ${U64.to_str(review_for(model.reviews, card.id).box)} · due day ${U64.to_str(review_for(model.reviews, card.id).due_day)}"),
        ])
    }
    controls = Ui.toolbar("Study Controls", [
        Ui.button("next", "Next Due Card"),
        Ui.button("show", if model.revealed { "Hide Answer" } else { "Reveal Answer" }),
        Ui.button("remember", "Remembered"),
        Ui.button("miss", "Missed"),
    ])
    add_form = Ui.form("add_card", [
        Ui.field("text", "Prompt", "front", model.front_input),
        Ui.field("text", "Answer", "back", model.back_input),
        Ui.button("add_card", "Add Card"),
    ])
    import_form = Ui.form("import_deck", [
        Ui.field("text", "Portable deck JSON", "deck", model.import_input),
        Ui.button("import_deck", "Import Deck"),
    ])
    progress_form = Ui.form("restore_progress", [
        Ui.field("text", "Private progress JSON", "progress", model.progress_input),
        Ui.button("restore_progress", "Restore Progress"),
    ])
    exchange_panel = Ui.section("Portable Exchange", [
        Ui.button("deck", "Export Deck"),
        Ui.button("progress", "Export Personal Progress"),
        import_form,
        progress_form,
    ])
    status = Ui.status_bar_text("Study Status", "Day ${U64.to_str(model.day)} · ${U64.to_str(due_count(model.cards, model.reviews, model.day))} due · ${model.last_msg}")
    Ui.render_json(Ui.doc("Study Cards", Ui.document([Ui.page("Study Cards", [controls, add_form, card_panel, exchange_panel, status])]), [
        Ui.action("deck", "deck", "Export the portable deck"),
        Ui.action("progress", "progress", "Export personal progress"),
        Ui.action("next", "next", "Select the next due card"),
        Ui.action("show", "show", "Reveal or hide the answer"),
        Ui.action("remember", "remember", "Remembered this card"),
        Ui.action("miss", "miss", "Missed this card"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    content = match selected_card(model) {
        None => ["No cards. Add one with: add prompt | answer"]
        Some(card) => [
            "CARD: ${card.id}",
            "FRONT: ${card.front}",
            if !has_answer(card) { "BACK: Source unavailable. Enter next to review saved answers." } else if model.revealed { "BACK: ${card.back}" } else { "BACK: (hidden; enter show)" },
            "BOX: ${U64.to_str(review_for(model.reviews, card.id).box)} DUE: ${U64.to_str(review_for(model.reviews, card.id).due_day)}",
        ]
    }
    Line.format_lines(List.concat(
        ["STUDY day=${U64.to_str(model.day)} cards=${U64.to_str(List.len(model.cards))} due=${U64.to_str(due_count(model.cards, model.reviews, model.day))}"],
        List.append(content, model.last_msg),
    ))
}

status_line : Model -> Str
status_line = |model| "STATUS day=${U64.to_str(model.day)} cards=${U64.to_str(List.len(model.cards))} due=${U64.to_str(due_count(model.cards, model.reviews, model.day))}"

split_front_back : Str -> { ok : Bool, front : Str, back : Str }
split_front_back = |raw| {
    bytes = Str.to_utf8(raw)
    split = find_byte(bytes, 0, 124)
    if split >= List.len(bytes) {
        { ok: Bool.False, front: "", back: "" }
    } else {
        left = trim_text(RocText.text_of(List.sublist(bytes, { start: 0, len: split })))
        right = trim_text(RocText.text_of(List.sublist(bytes, { start: split + 1, len: List.len(bytes) - split - 1 })))
        { ok: left != "" and right != "", front: left, back: right }
    }
}

tail_after_first_space : Str -> Str
tail_after_first_space = |raw| {
    bytes = Str.to_utf8(raw)
    stop = find_space(bytes, 0)
    if stop >= List.len(bytes) { "" } else { RocText.text_of(List.sublist(bytes, { start: stop + 1, len: List.len(bytes) - stop - 1 })) }
}

find_space : List(U8), U64 -> U64
find_space = |bytes, idx| if idx >= List.len(bytes) { idx } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { idx } else { find_space(bytes, idx + 1) }

find_byte : List(U8), U64, U8 -> U64
find_byte = |bytes, idx, wanted| if idx >= List.len(bytes) { idx } else if byte_at(bytes, idx) == wanted { idx } else { find_byte(bytes, idx + 1, wanted) }

trim_text : Str -> Str
trim_text = |raw| {
    bytes = Str.to_utf8(raw)
    start = trim_start(bytes, 0)
    end = trim_end(bytes, List.len(bytes))
    if end <= start { "" } else { RocText.text_of(List.sublist(bytes, { start: start, len: end - start })) }
}

trim_start : List(U8), U64 -> U64
trim_start = |bytes, idx| if idx >= List.len(bytes) { idx } else if is_space(byte_at(bytes, idx)) { trim_start(bytes, idx + 1) } else { idx }

trim_end : List(U8), U64 -> U64
trim_end = |bytes, end| if end == 0 { 0 } else if is_space(byte_at(bytes, end - 1)) { trim_end(bytes, end - 1) } else { end }

is_space : U8 -> Bool
is_space = |b| b == 32 or b == 9 or b == 10 or b == 13

text_bytes : Str -> U64
text_bytes = |s| List.len(Str.to_utf8(s))

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8

parse_u64_or : Str, U64 -> U64
parse_u64_or = |raw, fallback| match U64.from_str(trim_text(raw)) {
    Ok(n) => n
    Err(_) => fallback
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(value) => match RocJson.as_string(value) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_value_or : RocJson, Str -> RocJson
json_value_or = |doc, key| match RocJson.get(doc, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(value) => match RocJson.as_number(value) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

encode_json_safe : RocJson -> Str
encode_json_safe = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => "{}"
}

# Model oracle: a varied sequence of day moves preserves monotonicity and the upper bound.
expect {
    days = [0.U64, 1.U64, 2.U64, 13.U64, 365000.U64, 12.U64, 365001.U64, 14.U64]
    bounded = List.fold(days, init(0), |state, requested| update(state, 1, "day ${U64.to_str(requested)}"))
    bounded.day == max_day
        and day_sequence_is_monotone(days, 0, 0)
}

day_sequence_is_monotone : List(U64), U64, U64 -> Bool
day_sequence_is_monotone = |days, idx, current| {
    if idx >= List.len(days) {
        Bool.True
    } else {
        requested = List.get(days, idx) ?? 0
        next = if requested > max_day { max_day } else if requested < current { current } else { requested }
        next >= current and day_sequence_is_monotone(days, idx + 1, next)
    }
}

# Browser form oracle: a submitted semantic form uses the same validated card creator as stdio.
expect {
    event = "{\"kind\":\"submit\",\"action_id\":\"add_card\",\"values\":{\"front\":\"猫\",\"back\":\"cat\"}}"
    made = update(init(0), 1, event)
    List.len(made.cards) == 1
        and match List.get(made.cards, 0) {
            Ok(card) => card.id == "card-1" and card.front == "猫" and card.back == "cat"
            Err(_) => Bool.False
        }
}

# Scheduler model oracle: miss is due next day; a recall at box 0 advances to a one-day interval.
expect {
    m0 = update(init(0), 1, "add こんにちは | hello")
    m1 = update(m0, 1, "show")
    m2 = update(m1, 1, "miss")
    missed = review_for(m2.reviews, "card-1")
    m3 = update(m2, 1, "day 1")
    m4 = update(m3, 1, "next")
    m5 = update(m4, 1, "show")
    m6 = update(m5, 1, "remember")
    recalled = review_for(m6.reviews, "card-1")
    missed.due_day == 1
        and m4.selected == 0
        and recalled.box == 1
        and recalled.interval == 1
        and recalled.due_day == 2
}

# Atomic import oracle: a malformed later card cannot partially replace an existing deck.
expect {
    m0 = update(init(0), 1, "add Original | Answer")
    m1 = update(m0, 1, "import {\"v\":1,\"cards\":[{\"id\":\"ok\",\"front\":\"New\",\"back\":\"Card\"},{\"id\":\"bad\",\"front\":\"missing answer\"}]}")
    deck_export(m1.cards) == deck_export(m0.cards)
        and Str.contains(m1.last_msg, "ERR import_card_fields")
}

# Portable deck oracle: exchange JSON contains card content and no private schedule fields.
expect {
    m0 = update(init(0), 1, "add 雪 | snow")
    deck = deck_export(m0.cards)
    Str.contains(deck, "雪")
        and Str.contains(deck, "snow")
        and !Str.contains(deck, "due_day")
        and !Str.contains(deck, "\"box\"")
}

# Snapshot oracle: personal review restore changes day and grades without replacing portable card content.
expect {
    start = update(init(0), 1, "add Unicode 猫 | cat")
    revealed = update(start, 1, "show")
    remembered = update(revealed, 1, "remember")
    saved = progress_export(remembered.day, remembered.reviews)
    exchanged = update(remembered, 1, "import {\"v\":1,\"cards\":[{\"id\":\"card-1\",\"front\":\"Nouveau\",\"back\":\"New answer\"}]}")
    restored = update(exchanged, 1, "restore ${saved}")
    card = selected_card(restored)
    state = review_for(restored.reviews, "card-1")
    card_matches = match card {
        Some(c) => c.id == "card-1" and c.front == "Nouveau" and c.back == "New answer"
            and match c.answer_mode { RetainedCopy => Bool.True, ReferenceOnly => Bool.False }
            and match c.source_relation { None => Bool.True, Some(_) => Bool.False }
        None => Bool.False
    }
    card_matches and restored.day == remembered.day
        and state.box == 1
        and state.due_day == 1
}

# Host snapshot oracle: the local app snapshot round-trips both deck and progress while exports remain separate.
expect {
    start = update(init(0), 1, "add 猫 | cat")
    marked = update(update(start, 1, "show"), 1, "remember")
    round_trip = restore(snapshot(marked))
    deck_export(round_trip.cards) == deck_export(marked.cards)
        and round_trip.reviews == marked.reviews
        and round_trip.day == marked.day
        and !Str.contains(deck_export(marked.cards), "due_day")
        and Str.contains(progress_export(marked.day, marked.reviews), "\"box\"")
}

# Source-revision oracle: the strict v2 model preserves exact source identity and explicit answer mode.
expect {
    source_deck = "{\"v\":2,\"cards\":[{\"id\":\"ref\",\"front\":\"What grew in spring?\",\"answer_mode\":\"reference-only\",\"source_relation\":{\"format\":\"id.study-source-relation.v1\",\"citation_format\":\"id.atlas-quote.v1\",\"source\":{\"source_id\":\"note-a\",\"revision_id\":\"r1\"},\"provenance_id\":\"pub-r1\",\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"selector\":{\"type\":\"TextQuoteSelector\",\"exact_sha256\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"}}}]}"
    match decode_deck(source_deck) {
        Ok(cards) => deck_export(cards) == source_deck
        Err(_) => Bool.False
    }
}

# Offline review oracle: even a legacy revealed flag grants no grade.
expect {
    local = update(init(0), 1, "add orchard | spring")
    match selected_card(local) {
        None => Bool.False
        Some(card) => {
            blocked = { ..card, answer_mode: ReferenceOnly, back: "" }
            mixed = { ..local, cards: [blocked, { ..card, id: "other" }], revealed: Bool.True }
            denied = List.fold(["remember", "show", "miss", "reveal"], mixed, |m, cmd| update(m, 1, cmd))
            next = update(denied, 1, "next")
            !denied.revealed and denied.reviews == mixed.reviews
                and denied.last_msg == "ERR source_unavailable"
                and next.selected == 1 and !next.revealed
        }
    }
}

# Invalid progress restore oracle: malformed snapshots leave day and grades intact.
expect {
    m0 = update(init(0), 1, "add prompt | answer")
    m1 = update(update(m0, 1, "show"), 1, "remember")
    rejected = update(m1, 1, "restore {\"v\":1,\"day\":999999,\"reviews\":[]}")
    rejected.day == m1.day
        and rejected.reviews == m1.reviews
        and Str.contains(rejected.last_msg, "ERR restore_day")
}
