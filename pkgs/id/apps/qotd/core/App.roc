import lib.Ui
import lib.Line
import lib.RocJson

## Quote of the Day (QOTD) — Pure deterministic daily quote viewer.
##
## Features:
## - Curated built-in corpus of 10 classic programming and systems quotes.
## - Deterministic daily quote selection by `YYYY-MM-DD` date string or numeric
##   day seed (identical date always selects the identical quote).
## - Empty-corpus fallback (`clear_corpus`): cleanly falls back to a curated
##   quote with `fallback: true` and non-empty text.
## - Quote submission (`submit <author> | <text>` or `add <text>`), date
##   selection (`date <YYYY-MM-DD>`), navigation (`next`, `prev`), corpus reset
##   (`reset_corpus`), and oversize banner test (`oversize`).
## - Unicode-aware banner truncation: `banner` is guaranteed `<= 120` chars;
##   any formatted quote exceeding 120 chars truncates to 119 chars + `…` (`\u(2026)`).

Quote : {
    author : Str,
    text : Str,
}

ResolvedQuote : {
    author : Str,
    text : Str,
    banner : Str,
    banner_chars : U64,
    fallback : Bool,
    selected_index : U64,
}

Model : {
    corpus : List(Quote),
    date_seed : Str,
    offset : U64,
    oversize_mode : Bool,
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

default_corpus : List(Quote)
default_corpus = [
    { author: "Edsger W. Dijkstra", text: "Simplicity is prerequisite for reliability." },
    { author: "Ken Thompson", text: "When in doubt, use brute force." },
    { author: "Brian Kernighan", text: "Debugging is twice as hard as writing the code in the first place." },
    { author: "Donald Knuth", text: "Premature optimization is the root of all evil." },
    { author: "C. A. R. Hoare", text: "Make it so simple that there are obviously no deficiencies." },
    { author: "Alan Perlis", text: "Simplicity does not precede complexity, but follows it." },
    { author: "Rob Pike", text: "Data dominates; choose the right data structures and algorithms follow." },
    { author: "Butler Lampson", text: "All problems in computer science can be solved by another level of indirection." },
    { author: "Fred Brooks", text: "Adding manpower to a late software project makes it later." },
    { author: "Barbara Liskov", text: "Modular design is the key to building systems that endure." },
]

fallback_quote : Quote
fallback_quote = {
    author: "Edsger W. Dijkstra",
    text: "Simplicity is prerequisite for reliability.",
}

oversize_quote : Quote
oversize_quote = {
    author: "Systems Engineering Handbook",
    text: "Reliable distributed systems emerge when every protocol boundary enforces strict invariants, explicit capability separation, deterministic replay, lossless snapshots, and calm legible degradation under partial failure across every transport surface.",
}

init : U64 -> Model
init = |seed| {
    date_seed = if seed == 0 { "2026-11-30" } else { U64.to_str(seed) }
    {
        corpus: default_corpus,
        date_seed: date_seed,
        offset: 0,
        oversize_mode: Bool.False,
        steps: 0,
        last_msg: "READY qotd date=${date_seed} corpus=${U64.to_str(List.len(default_corpus))}",
    }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => model
        "date" => handle_date(model, cmd)
        "submit" => handle_submit(model, cmd)
        "add" => handle_add(model, cmd)
        "next" => handle_step(model, Bool.True)
        "prev" => handle_step(model, Bool.False)
        "clear_corpus" => {
            ..model,
            corpus: [],
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "CORPUS_CLEARED fallback=true",
        }
        "reset_corpus" => {
            ..model,
            corpus: default_corpus,
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "CORPUS_RESET size=${U64.to_str(List.len(default_corpus))}",
        }
        "oversize" => {
            next_m = {
                ..model,
                oversize_mode: Bool.True,
                steps: model.steps + 1,
                last_msg: "",
            }
            resolved = active_quote(next_m)
            {
                ..next_m,
                last_msg: "OVERSIZE_BANNER chars=${U64.to_str(resolved.banner_chars)} ${resolved.banner}",
            }
        }
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: date <YYYY-MM-DD> | submit <author> | <text> | add <text> | next | prev | clear_corpus | reset_corpus | oversize | quit",
        }
        "quit" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "BYE qotd",
        }
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command}",
        }
    }
}

handle_date : Model, Line.Command -> Model
handle_date = |model, cmd| {
    d = trim_str(Line.format_line(tail_after_first_space(cmd.raw)))
    if d == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_date",
        }
    } else if !valid_date_seed(d) {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_date",
        }
    } else {
        next_m = {
            ..model,
            date_seed: d,
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "",
        }
        resolved = active_quote(next_m)
        {
            ..next_m,
            last_msg: "DATE=${d} index=${U64.to_str(resolved.selected_index)} ${resolved.banner}",
        }
    }
}

# Keep decimal seeds opaque for stable hashing; only calendar-shaped
# inputs are interpreted using the proleptic Gregorian month lengths.
valid_date_seed : Str -> Bool
valid_date_seed = |value| {
    bytes = Str.to_utf8(value)
    if !List.is_empty(bytes) and List.all(bytes, is_date_digit) {
        Bool.True
    } else if List.len(bytes) != 10 or byte_at(bytes, 4) != 45 or byte_at(bytes, 7) != 45 {
        Bool.False
    } else {
        year_bytes = List.sublist(bytes, { start: 0, len: 4 })
        month_bytes = List.sublist(bytes, { start: 5, len: 2 })
        day_bytes = List.sublist(bytes, { start: 8, len: 2 })
        if List.all(year_bytes, is_date_digit) and List.all(month_bytes, is_date_digit) and List.all(day_bytes, is_date_digit) {
            year = date_part(year_bytes)
            month = date_part(month_bytes)
            day = date_part(day_bytes)
            leap = year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
            last = match month {
                2 => if leap { 29 } else { 28 }
                4 | 6 | 9 | 11 => 30
                _ => 31
            }
            year > 0 and month >= 1 and month <= 12 and day >= 1 and day <= last
        } else {
            Bool.False
        }
    }
}

is_date_digit : U8 -> Bool
is_date_digit = |b| b >= 48 and b <= 57

date_part : List(U8) -> U64
date_part = |digits| List.fold(digits, 0.U64, |acc, b| acc * 10 + (b - 48).to_u64())

handle_submit : Model, Line.Command -> Model
handle_submit = |model, cmd| {
    body = trim_str(tail_after_first_space(cmd.raw))
    if body == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_quote",
        }
    } else {
        split = split_once_byte(body, 124)
        author = if split.found {
            a = trim_str(split.left)
            if a == "" { "Anonymous" } else { a }
        } else {
            "Anonymous"
        }
        text = if split.found {
            trim_str(split.right)
        } else {
            trim_str(split.left)
        }
        if text == "" {
            {
                ..model,
                steps: model.steps + 1,
                last_msg: "ERROR: empty_quote_text",
            }
        } else {
            append_quote_and_select(model, { author: author, text: text })
        }
    }
}

handle_add : Model, Line.Command -> Model
handle_add = |model, cmd| {
    text = trim_str(tail_after_first_space(cmd.raw))
    if text == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_quote_text",
        }
    } else {
        append_quote_and_select(model, { author: "Anonymous", text: text })
    }
}

append_quote_and_select : Model, Quote -> Model
append_quote_and_select = |model, q| {
    new_corpus = List.append(model.corpus, q)
    n = List.len(new_corpus)
    target_idx = n - 1
    base_idx = hash_seed(model.date_seed) % n
    new_offset = if target_idx >= base_idx {
        target_idx - base_idx
    } else {
        n - (base_idx - target_idx)
    }
    banner = format_banner(q)
    {
        ..model,
        corpus: new_corpus,
        offset: new_offset,
        oversize_mode: Bool.False,
        steps: model.steps + 1,
        last_msg: "SUBMITTED size=${U64.to_str(n)} ${banner}",
    }
}

handle_step : Model, Bool -> Model
handle_step = |model, forward| {
    n = List.len(model.corpus)
    if n == 0 {
        {
            ..model,
            offset: 0,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "FALLBACK_ACTIVE corpus=0",
        }
    } else {
        next_offset = if forward {
            (model.offset + 1) % n
        } else {
            (model.offset + n - (1 % n)) % n
        }
        next_m = {
            ..model,
            offset: next_offset,
            oversize_mode: Bool.False,
            steps: model.steps + 1,
            last_msg: "",
        }
        resolved = active_quote(next_m)
        dir_label = if forward { "NEXT" } else { "PREV" }
        {
            ..next_m,
            last_msg: "${dir_label} index=${U64.to_str(resolved.selected_index)} ${resolved.banner}",
        }
    }
}

# --- Deterministic Selection & Banner Truncation ---------------------------

active_quote : Model -> ResolvedQuote
active_quote = |model| {
    if model.oversize_mode {
        banner = format_banner(oversize_quote)
        {
            author: oversize_quote.author,
            text: oversize_quote.text,
            banner: banner,
            banner_chars: count_chars(banner),
            fallback: List.is_empty(model.corpus),
            selected_index: 0,
        }
    } else {
        n = List.len(model.corpus)
        if n == 0 {
            banner = format_banner(fallback_quote)
            {
                author: fallback_quote.author,
                text: fallback_quote.text,
                banner: banner,
                banner_chars: count_chars(banner),
                fallback: Bool.True,
                selected_index: 0,
            }
        } else {
            idx = (hash_seed(model.date_seed) + model.offset) % n
            q = List.get(model.corpus, idx) ?? fallback_quote
            banner = format_banner(q)
            {
                author: q.author,
                text: q.text,
                banner: banner,
                banner_chars: count_chars(banner),
                fallback: Bool.False,
                selected_index: idx,
            }
        }
    }
}

hash_seed : Str -> U64
hash_seed = |seed_str| {
    bytes = Str.to_utf8(seed_str)
    List.fold(bytes, 5381, |acc, b| {
        ((acc * 33) + b.to_u64() + 17) % 1000000007
    })
}

format_banner : Quote -> Str
format_banner = |q| {
    clean_text = Line.format_line(q.text)
    clean_author = Line.format_line(q.author)
    raw = "\"${clean_text}\" — ${clean_author}"
    truncate_banner_120(raw)
}

## Truncate UTF-8 text to at most 120 Unicode scalar characters.
## If > 120 chars, take first 119 chars and append `…` (U+2026: 0xE2 0x80 0xA6).
truncate_banner_120 : Str -> Str
truncate_banner_120 = |raw| {
    bytes = Str.to_utf8(raw)
    total_chars = utf8_char_count_bytes(bytes)
    if total_chars <= 120 {
        bytes_to_str(bytes)
    } else {
        cut = byte_offset_for_chars(bytes, 0, List.len(bytes), 0, 119)
        prefix = List.sublist(bytes, { start: 0, len: cut })
        with_ellipsis = List.concat(prefix, [226, 128, 166])
        bytes_to_str(with_ellipsis)
    }
}

count_chars : Str -> U64
count_chars = |s| utf8_char_count_bytes(Str.to_utf8(s))

utf8_char_count_bytes : List(U8) -> U64
utf8_char_count_bytes = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)

byte_offset_for_chars : List(U8), U64, U64, U64, U64 -> U64
byte_offset_for_chars = |bytes, idx, len, seen, limit| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        is_lead = b < 128 or b >= 192
        if is_lead and seen >= limit {
            idx
        } else {
            next_seen = if is_lead { seen + 1 } else { seen }
            byte_offset_for_chars(bytes, idx + 1, len, next_seen, limit)
        }
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    q = active_quote(model)
    badge = if q.fallback {
        Ui.alert("warning", "Empty corpus fallback active (curated quote displayed)")
    } else if model.oversize_mode {
        Ui.alert("info", "Oversize banner truncated to ${U64.to_str(q.banner_chars)} chars")
    } else {
        Ui.alert("success", "Deterministic daily quote for ${model.date_seed}")
    }

    corpus_items = if List.is_empty(model.corpus) {
        [Ui.item_text("(corpus empty — curated fallback active)")]
    } else {
        List.map_with_index(model.corpus, |item, idx| {
            marker = if idx == q.selected_index and !model.oversize_mode { "* " } else { "  " }
            Ui.item_text("${marker}${item.author}: ${item.text}")
        })
    }

    status_bar = Ui.status_bar_text(
        "qotd",
        "date=${model.date_seed} corpus=${U64.to_str(List.len(model.corpus))} fallback=${bool_str(q.fallback)} banner_chars=${U64.to_str(q.banner_chars)} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("Quote of the Day", [
            Ui.heading(1, "Quote of the Day"),
            badge,
            Ui.card("Daily Banner (<= 120 chars)", [
                Ui.strong(q.banner),
                Ui.text("Text: ${q.text}"),
                Ui.emphasis("— ${q.author}"),
            ]),
            Ui.panel("Curated Corpus (${U64.to_str(List.len(model.corpus))})", [
                Ui.list("ordered", corpus_items),
            ]),
            status_bar,
        ]),
    ])

    doc = Ui.doc("Quote of the Day", root, [
        Ui.action("prev", "prev", "Previous"),
        Ui.action("next", "next", "Next"),
        Ui.action("oversize", "oversize", "Test Oversize Banner"),
        Ui.action("clear", "clear_corpus", "Clear Corpus"),
        Ui.action("reset", "reset_corpus", "Reset Corpus"),
    ])
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    q = active_quote(model)
    header = "QOTD date=${model.date_seed} corpus=${U64.to_str(List.len(model.corpus))} fallback=${bool_str(q.fallback)} index=${U64.to_str(q.selected_index)} banner_chars=${U64.to_str(q.banner_chars)}"
    banner_line = "BANNER: ${q.banner}"
    Line.format_lines([header, banner_line, model.last_msg])
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    q = active_quote(model)
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("qotd") },
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "date", value: RocJson.String(model.date_seed) },
            { key: "author", value: RocJson.String(q.author) },
            { key: "text", value: RocJson.String(q.text) },
            { key: "banner", value: RocJson.String(q.banner) },
            { key: "banner_chars", value: RocJson.Number(U64.to_str(q.banner_chars)) },
            { key: "fallback", value: RocJson.Bool(q.fallback) },
            { key: "oversize", value: RocJson.Bool(model.oversize_mode) },
            { key: "corpus_size", value: RocJson.Number(U64.to_str(List.len(model.corpus))) },
            { key: "selected_index", value: RocJson.Number(U64.to_str(q.selected_index)) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    corpus_j = List.map(model.corpus, |item| {
        RocJson.Object([
            { key: "author", value: RocJson.String(item.author) },
            { key: "text", value: RocJson.String(item.text) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("QOTD1") },
            { key: "corpus", value: RocJson.Array(corpus_j) },
            { key: "date_seed", value: RocJson.String(model.date_seed) },
            { key: "offset", value: RocJson.Number(U64.to_str(model.offset)) },
            { key: "oversize_mode", value: RocJson.Bool(model.oversize_mode) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "QOTD1" {
            init(0)
        } else {
            date_seed = json_str_or(obj, "date_seed", "2026-11-30")
            {
                corpus: decode_corpus(obj),
                date_seed: if date_seed == "" { "2026-11-30" } else { date_seed },
                offset: json_u64_or(obj, "offset", 0),
                oversize_mode: json_bool_or(obj, "oversize_mode", Bool.False),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: json_str_or(obj, "last_msg", "READY qotd"),
            }
        }
}

decode_corpus : RocJson -> List(Quote)
decode_corpus = |obj| match RocJson.get(obj, "corpus") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            t = json_str_or(it, "text", "")
            a = json_str_or(it, "author", "Anonymous")
            if t != "" {
                List.append(acc, { author: a, text: t })
            } else {
                acc
            }
        })
        Err(_) => default_corpus
    }
    Err(_) => default_corpus
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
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

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
}

split_once_byte : Str, U8 -> { found : Bool, left : Str, right : Str }
split_once_byte = |s, sep| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    pos = find_byte(bytes, sep, 0, len)
    if pos >= len {
        { found: Bool.False, left: bytes_to_str(bytes), right: "" }
    } else {
        left_b = List.sublist(bytes, { start: 0, len: pos })
        right_b = List.sublist(bytes, { start: pos + 1, len: len - pos - 1 })
        { found: Bool.True, left: bytes_to_str(left_b), right: bytes_to_str(right_b) }
    }
}

find_byte : List(U8), U8, U64, U64 -> U64
find_byte = |bytes, needle, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == needle { idx } else { find_byte(bytes, needle, idx + 1, len) }

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len {
        ""
    } else {
        bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 }))
    }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

trim_str : Str -> Str
trim_str = |s| bytes_to_str(trim_spaces_bytes(Str.to_utf8(Line.format_line(s))))

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit Expect Tests -----------------------------------------------------

# 1. Built-in curated corpus has >= 8 quotes and deterministic date selection
expect {
    m0 = init(0)
    m_a = update(m0, 1, "date 2026-11-30")
    m_b = update(update(m0, 1, "date 2026-12-01"), 1, "date 2026-11-30")
    qa = active_quote(m_a)
    qb = active_quote(m_b)
    List.len(m0.corpus) >= 8
    and !qa.fallback
    and qa.text == qb.text
    and qa.author == qb.author
    and qa.banner == qb.banner
}

# 2. Empty-corpus fallback sets fallback == true and returns non-empty curated text
expect {
    m0 = init(0)
    m1 = update(m0, 1, "clear_corpus")
    q = active_quote(m1)
    m2 = update(m1, 1, "reset_corpus")
    q2 = active_quote(m2)
    q.fallback
    and q.text != ""
    and q.banner != ""
    and List.is_empty(m1.corpus)
    and !q2.fallback
    and List.len(m2.corpus) >= 8
}

# 3. Quote submission via submit <author> | <text> and add <text>
expect {
    m0 = init(0)
    n0 = List.len(m0.corpus)
    m1 = update(m0, 1, "submit Grace Hopper | One accurate measurement is worth a thousand expert opinions.")
    q1 = active_quote(m1)
    m2 = update(m1, 1, "add Keep calm and verify invariants.")
    q2 = active_quote(m2)
    List.len(m1.corpus) == n0 + 1
    and q1.author == "Grace Hopper"
    and q1.text == "One accurate measurement is worth a thousand expert opinions."
    and List.len(m2.corpus) == n0 + 2
    and q2.author == "Anonymous"
    and q2.text == "Keep calm and verify invariants."
}

# 4. Oversize banner truncation: <= 120 chars and ends with U+2026 ellipsis
expect {
    m0 = init(0)
    m1 = update(m0, 1, "oversize")
    q = active_quote(m1)
    q.banner_chars <= 120
    and q.banner_chars == 120
    and Str.ends_with(q.banner, "\u(2026)")
    and !Line.has_escape(q.banner)
}

# 5. Next/prev navigation wraps deterministically across corpus
expect {
    m0 = init(0)
    q0 = active_quote(m0)
    m1 = update(m0, 1, "next")
    q1 = active_quote(m1)
    m2 = update(m1, 1, "prev")
    q2 = active_quote(m2)
    q1.selected_index != q0.selected_index
    and q2.selected_index == q0.selected_index
    and q2.text == q0.text
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants, escape-free stdio
expect {
    m0 = init(0)
    v = view(m0)
    l = layout(m0, 100, 30)
    r = records(m0)
    sv = stdio_view(m0)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"qotd\"")
    and Str.contains(r, "\"fallback\":false")
    and wants(m0) == "{}"
    and !Line.has_escape(sv)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "date 2026-12-15")
    m2 = update(m1, 1, "submit Ada Lovelace | Analytical elegance endures.")
    m3 = update(m2, 1, "oversize")
    s1 = snapshot(m3)
    rt = restore(s1)
    bad = restore("not-a-valid-snapshot")
    snapshot(rt) == s1
    and records(rt) == records(m3)
    and view(rt) == view(m3)
    and snapshot(bad) == snapshot(init(0))
}

expect {
    leap = update(init(0), 1, "date 2000-02-29")
    viewed = update(leap, 1, "next")
    bad_century = update(viewed, 1, "date 1900-02-29")
    bad_month = update(viewed, 1, "date 2026-13-01")
    bad_text = update(viewed, 1, "date tomorrow")
    numeric = update(viewed, 1, "date 123")
    leap.date_seed == "2000-02-29"
    and bad_century.last_msg == "ERROR: invalid_date"
    and bad_century.date_seed == viewed.date_seed
    and bad_century.offset == viewed.offset
    and bad_month.last_msg == "ERROR: invalid_date"
    and bad_text.last_msg == "ERROR: invalid_date"
    and numeric.date_seed == "123"
    and numeric.offset == 0
}
