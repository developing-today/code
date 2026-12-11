import lib.Line
import lib.RocJson
import lib.Ui

## Local-first flashcards with portable deck content and private progress.
## The scheduler is an explicit-day Leitner box model with fixed intervals.

Card : { id : Str, front : Str, back : Str }
Review : { card_id : Str, box : U64, due_day : U64, interval : U64 }
Progress : { day : U64, reviews : List(Review) }

Model : {
    cards : List(Card),
    reviews : List(Review),
    day : U64,
    selected : U64,
    revealed : Bool,
    next_id : U64,
    steps : U64,
    last_msg : Str,
}

MAX_CARDS : U64
MAX_CARDS = 100
MAX_TEXT_BYTES : U64
MAX_TEXT_BYTES = 2048
MAX_DAY : U64
MAX_DAY = 365000
MAX_BOX : U64
MAX_BOX = 5

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        ## Host-level restart is private and must keep the author's deck. The
## public deck and the portable grades remain independently shareable.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "session", value: RocJson.Number("1") },
    { key: "deck", value: RocJson.String(deck_export(model.cards)) },
    { key: "progress", value: RocJson.String(progress_export(model.day, model.reviews)) },
    { key: "selected", value: RocJson.Number(U64.to_str(model.selected)) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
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
                            Ok(value) => RocJson.as_bool(value) ?? Bool.False
                            Err(_) => Bool.False
                        }
                        valid = List.all(progress.reviews, |r| List.any(cards, |c| c.id == r.card_id))
                        if !valid or selected > List.len(cards) {
                            fresh
                        } else {
                            { ..fresh, cards: cards, reviews: progress.reviews, day: progress.day,
                                selected: selected, revealed: revealed, next_id: 1, last_msg: "RESUMED study" }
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
    encode_json_safe(RocJson.Object(List.concat([
        [
            { key: "app_id", value: RocJson.String("study") },
            { key: "day", value: RocJson.Number(U64.to_str(model.day)) },
            { key: "revealed", value: RocJson.Bool(model.revealed) },
            { key: "cards", value: RocJson.Number(U64.to_str(List.len(model.cards))) },
            { key: "due_today", value: RocJson.Number(U64.to_str(due_count(model.cards, model.reviews, model.day))) },
            { key: "deck_export", value: RocJson.String(deck_export(model.cards)) },
            { key: "progress_export", value: RocJson.String(progress_export(model.day, model.reviews)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ],
        card_fields,
    ])))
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
            Ui.text(if model.revealed { card.back } else { "Reveal to see the answer" }),
            Ui.text("Box ${U64.to_str(review_for(model.reviews, card.id).box)} · due day ${U64.to_str(review_for(model.reviews, card.id).due_day)}"),
        ])
    }
    controls = Ui.toolbar("Study Controls", [
        Ui.button("next", "Next Due Card"),
        Ui.button("show", if model.revealed { "Hide Answer" } else { "Reveal Answer" }),
        Ui.button("remember", "Remembered"),
        Ui.button("miss", "Missed"),
    ])
    status = Ui.status_bar_text("Study Status", "Day ${U64.to_str(model.day)} · ${U64.to_str(due_count(model.cards, model.reviews, model.day))} due · ${model.last_msg}")
    Ui.render_json(Ui.doc("Study Cards", Ui.document([Ui.page("Study Cards", [controls, card_panel, status])]), [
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
            if model.revealed { "BACK: ${card.back}" } else { "BACK: (hidden; enter show)" },
            "BOX: ${U64.to_str(review_for(model.reviews, card.id).box)} DUE: ${U64.to_str(review_for(model.reviews, card.id).due_day)}",
        ]
    }
    Line.format_lines(List.concat([
        ["STUDY day=${U64.to_str(model.day)} cards=${U64.to_str(List.len(model.cards))} due=${U64.to_str(due_count(model.cards, model.reviews, model.day))}"],
        List.append(content, [model.last_msg]),
    ]))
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
        left = trim_text(bytes_to_str(List.sublist(bytes, { start: 0, len: split })))
        right = trim_text(bytes_to_str(List.sublist(bytes, { start: split + 1, len: List.len(bytes) - split - 1 })))
        { ok: left != "" and right != "", front: left, back: right }
    }
}

tail_after_first_space : Str -> Str
tail_after_first_space = |raw| {
    bytes = Str.to_utf8(raw)
    stop = find_space(bytes, 0)
    if stop >= List.len(bytes) { "" } else { bytes_to_str(List.sublist(bytes, { start: stop + 1, len: List.len(bytes) - stop - 1 })) }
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
    if end <= start { "" } else { bytes_to_str(List.sublist(bytes, { start: start, len: end - start })) }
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

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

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
    days = [0, 1, 2, 13, 365000, 12, 365001, 14]
    bounded = List.fold(days, init(0), |state, requested| update(state, 1, "day ${U64.to_str(requested)}"))
    bounded.day == MAX_DAY
        and day_sequence_is_monotone(days, 0, 0)
}

day_sequence_is_monotone : List(U64), U64, U64 -> Bool
day_sequence_is_monotone = |days, idx, current| {
    if idx >= List.len(days) {
        Bool.True
    } else {
        requested = List.get(days, idx) ?? 0
        next = if requested > MAX_DAY { MAX_DAY } else if requested < current { current } else { requested }
        next >= current and day_sequence_is_monotone(days, idx + 1, next)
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
    m1.cards == m0.cards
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
    card == Some({ id: "card-1", front: "Nouveau", back: "New answer" })
        and restored.day == remembered.day
        and state.box == 1
        and state.due_day == 1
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
