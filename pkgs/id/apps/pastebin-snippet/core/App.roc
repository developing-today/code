import kit.Commands
import kit.Panel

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

## A stored snippet: its lines, their SHA-256 hash in hex, a language label,
## the minute it was stored and its lease in minutes (0 for none).
Snippet : { hash : Str, text : List(Str), lang : Str, at : U64, ttl : U64 }

## `mode` picks the view: 0 none, 1 the draft, 2 the list, 3 a snippet, 4 a
## snippet's raw text and 5 a diff of snippets `a` and `b`. `log` holds the
## accepted commands, which are the snapshot.
Model : {
    clock : U64,
    draft : List(Str),
    snippets : List(Snippet),
    mode : U64,
    a : Str,
    b : Str,
    log : List(Str),
    message : Str,
    ok : Bool,
}

title = "Pastebin & Snippet Share"
app_id = "pastebin-snippet"
help = "Add text with line <text>, then paste to store it under its SHA-256 hash. Try example."
more = "Commands: line <text>, draft, clear, paste [lang <name>] [ttl <minutes>], get <hash>, raw <hash>, diff <hash> <hash>, list, wait <minutes>."
draft_message = "Enter more lines, or paste to store the draft."

live_max = 20
draft_max = 50
ttl_max = 10080
wait_max = 1000000

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { clock: 0, draft: [], snippets: [], mode: 0, a: "", b: "", log: [], message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 200 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "${more} ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words, raw)
}

example_commands : List(Str)
example_commands = ["line fn main() {", "line     println!(\"hello\");", "line }", "paste lang rust ttl 60"]

example : Model -> Model
example = |_model| List.fold(example_commands, init(0), |m, command| update(m, 1, command))

# --- text helpers --------------------------------------------------------------------

seq : U64 -> List(U64)
seq = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

plural : U64, Str -> Str
plural = |n, word| if n == 1 { "1 ${word}" } else { "${n.to_str()} ${word}s" }

byte_count : List(Str) -> U64
byte_count = |text| List.len(Str.to_utf8(Str.join_with(text, "\n")))

short : Str -> Str
short = |hash| Str.from_utf8_lossy(List.take_first(Str.to_utf8(hash), 12))

pad3 : U64 -> Str
pad3 = |n| if n < 10 { "  ${n.to_str()}" } else if n < 100 { " ${n.to_str()}" } else { n.to_str() }

numbered : List(Str) -> List(Str)
numbered = |text| List.map_with_index(text, |row, i| if row == "" { "${pad3(i + 1)} |" } else { "${pad3(i + 1)} | ${row}" })

## A whole number of 1 to 7 digits, or none.
parse_count : Str -> [Count(U64), NotCount]
parse_count = |word| {
    bytes = Str.to_utf8(word)
    if List.is_empty(bytes) or List.len(bytes) > 7 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        NotCount
    } else {
        Count(List.fold(bytes, 0, |n, b| n * 10 + (b - 48).to_u64()))
    }
}

is_hex : Str -> Bool
is_hex = |word| List.all(Str.to_utf8(word), |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

is_lang : Str -> Bool
is_lang = |word| {
    bytes = Str.to_utf8(word)
    List.len(bytes) >= 1 and List.len(bytes) <= 16 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 43 or b == 35 or b == 46 or b == 45)
}

## The line's bytes without a final LF or CRLF.
unterminated : List(U8) -> List(U8)
unterminated = |bytes| {
    if (List.last(bytes) ?? 0) == 10 {
        body = List.drop_last(bytes, 1)
        if (List.last(body) ?? 0) == 13 { List.drop_last(body, 1) } else { body }
    } else {
        bytes
    }
}

## The exact text after `line` and one space or tab, spaces kept.
line_text : Str -> List(U8)
line_text = |raw| {
    bytes = unterminated(Str.to_utf8(raw))
    lead = List.fold(bytes, { count: 0, done: Bool.False }, |st, b| if !st.done and (b == 32 or b == 9) { { count: st.count + 1, done: Bool.False } } else { { count: st.count, done: Bool.True } })
    List.drop_first(List.drop_first(bytes, lead.count + 4), 1)
}

printable : List(U8) -> Bool
printable = |bytes| List.all(bytes, |b| (b >= 32 or b == 9) and b != 127)

# --- SHA-256 (FIPS 180-4), in 64-bit words masked to 32 bits ---------------------------

mask32 : U64
mask32 = 0xFFFFFFFF

add32 : U64, U64 -> U64
add32 = |x, y| U64.bitwise_and(x + y, mask32)

rotr : U64, U8 -> U64
rotr = |x, n| U64.bitwise_and(U64.bitwise_or(U64.shr_zf_wrap(x, n), U64.shl_wrap(x, 32 - n)), mask32)

round_constants : List(U64)
round_constants = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]

initial_state : List(U64)
initial_state = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]

word_at : List(U64), U64 -> U64
word_at = |words, i| List.get(words, i) ?? 0

byte_word : List(U8), U64 -> U64
byte_word = |bytes, i| List.fold(seq(4), 0, |acc, k| U64.bitwise_or(U64.shl_wrap(acc, 8), (List.get(bytes, i + k) ?? 0).to_u64()))

## The 64-word message schedule of one 64-byte block.
schedule : List(U8), U64 -> List(U64)
schedule = |bytes, start| {
    first = List.map(seq(16), |i| byte_word(bytes, start + i * 4))
    List.fold(seq(48), first, |w, step| {
        i = step + 16
        x = word_at(w, i - 15)
        y = word_at(w, i - 2)
        s0 = U64.bitwise_xor(U64.bitwise_xor(rotr(x, 7), rotr(x, 18)), U64.shr_zf_wrap(x, 3))
        s1 = U64.bitwise_xor(U64.bitwise_xor(rotr(y, 17), rotr(y, 19)), U64.shr_zf_wrap(y, 10))
        List.append(w, add32(add32(word_at(w, i - 16), s0), add32(word_at(w, i - 7), s1)))
    })
}

compress : List(U64), List(U64) -> List(U64)
compress = |state, w| {
    start = { a: word_at(state, 0), b: word_at(state, 1), c: word_at(state, 2), d: word_at(state, 3), e: word_at(state, 4), f: word_at(state, 5), g: word_at(state, 6), h: word_at(state, 7) }
    done = List.fold(seq(64), start, |r, i| {
        big1 = U64.bitwise_xor(U64.bitwise_xor(rotr(r.e, 6), rotr(r.e, 11)), rotr(r.e, 25))
        choose = U64.bitwise_xor(U64.bitwise_and(r.e, r.f), U64.bitwise_and(U64.bitwise_xor(r.e, mask32), r.g))
        t1 = add32(add32(add32(r.h, big1), add32(choose, word_at(round_constants, i))), word_at(w, i))
        big0 = U64.bitwise_xor(U64.bitwise_xor(rotr(r.a, 2), rotr(r.a, 13)), rotr(r.a, 22))
        majority = U64.bitwise_xor(U64.bitwise_xor(U64.bitwise_and(r.a, r.b), U64.bitwise_and(r.a, r.c)), U64.bitwise_and(r.b, r.c))
        t2 = add32(big0, majority)
        { a: add32(t1, t2), b: r.a, c: r.b, d: r.c, e: add32(r.d, t1), f: r.e, g: r.f, h: r.g }
    })
    List.map_with_index([done.a, done.b, done.c, done.d, done.e, done.f, done.g, done.h], |x, i| add32(word_at(state, i), x))
}

hex_digit : U64 -> Str
hex_digit = |n| {
    code = if n < 10 { 48 + n.to_u8_wrap() } else { 87 + n.to_u8_wrap() }
    Str.from_utf8_lossy([code])
}

hex32 : U64 -> Str
hex32 = |x| Str.join_with(List.map(seq(8), |k| hex_digit(U64.bitwise_and(U64.shr_zf_wrap(x, (28 - k * 4).to_u8_wrap()), 15))), "")

sha256 : List(U8) -> Str
sha256 = |message| {
    size = List.len(message)
    zeros = (119 - size % 64) % 64
    bits = size * 8
    length = List.map(seq(8), |k| U64.shr_zf_wrap(bits, (56 - k * 8).to_u8_wrap()).to_u8_wrap())
    padded = List.concat(List.concat(List.append(message, 128), List.repeat(0, zeros)), length)
    blocks = List.len(padded) / 64
    digest = List.fold(seq(blocks), initial_state, |state, block| compress(state, schedule(padded, block * 64)))
    Str.join_with(List.map(digest, hex32), "")
}

text_hash : List(Str) -> Str
text_hash = |text| sha256(Str.to_utf8(Str.join_with(text, "\n")))

# --- snippets --------------------------------------------------------------------------

live : Model, Snippet -> Bool
live = |model, snip| snip.ttl == 0 or model.clock < snip.at + snip.ttl

live_count : Model -> U64
live_count = |model| List.len(List.keep_if(model.snippets, |snip| live(model, snip)))

lease : Snippet -> Str
lease = |snip| if snip.ttl == 0 { "no lease" } else { "lease ends at minute ${(snip.at + snip.ttl).to_str()}" }

gone : Snippet -> Str
gone = |snip| "Snippet ${short(snip.hash)} is gone: its lease ended at minute ${(snip.at + snip.ttl).to_str()}."

missing : Snippet
missing = { hash: "", text: [], lang: "", at: 0, ttl: 0 }

find : Model, Str -> Snippet
find = |model, hash| match List.find_first(model.snippets, |snip| snip.hash == hash) {
    Ok(snip) => snip
    Err(_) => missing
}

## Resolve a hash prefix of 4 to 64 hex digits to one live snippet.
resolve : Model, Str -> [Found(Snippet), Problem(Str)]
resolve = |model, word| {
    prefix = lower(word)
    size = List.len(Str.to_utf8(prefix))
    hits = List.keep_if(model.snippets, |snip| Str.starts_with(snip.hash, prefix))
    if size < 4 or size > 64 or !is_hex(prefix) {
        Problem("Give at least 4 hex digits of a snippet's hash.")
    } else if List.is_empty(hits) {
        Problem("No snippet's hash starts with ${prefix}.")
    } else if List.len(hits) > 1 {
        Problem("${List.len(hits).to_str()} snippets' hashes start with ${prefix}; give more digits.")
    } else {
        hit = List.first(hits) ?? missing
        if live(model, hit) { Found(hit) } else { Problem(gone(hit)) }
    }
}

## Line diff by longest common subsequence: "  " both, "- " first only, "+ " second only.
diff_lines : List(Str), List(Str) -> List(Str)
diff_lines = |first, second| {
    n = List.len(first)
    k = List.len(second)
    item = |xs, i| List.get(xs, i) ?? ""
    # rows_rev holds rows n down to 0, each stored from column k down to 0.
    rows_rev = List.fold(seq(n), [List.repeat(0, k + 1)], |acc, step| {
        i = n - 1 - step
        below = List.last(acc) ?? []
        row_rev = List.fold(seq(k), [0], |row, step2| {
            j = k - 1 - step2
            right = List.last(row) ?? 0
            diagonal = List.get(below, k - j - 1) ?? 0
            down = List.get(below, k - j) ?? 0
            value = if item(first, i) == item(second, j) { diagonal + 1 } else if down >= right { down } else { right }
            List.append(row, value)
        })
        List.append(acc, row_rev)
    })
    table = |i, j| List.get(List.get(rows_rev, n - i) ?? [], k - j) ?? 0
    walked = List.fold(seq(n + k), { i: 0, j: 0, out: [] }, |st, _step| {
        if st.i >= n and st.j >= k {
            st
        } else if st.i < n and st.j < k and item(first, st.i) == item(second, st.j) {
            { i: st.i + 1, j: st.j + 1, out: List.append(st.out, "  ${item(first, st.i)}") }
        } else if st.i < n and (st.j >= k or table(st.i + 1, st.j) >= table(st.i, st.j + 1)) {
            { i: st.i + 1, j: st.j, out: List.append(st.out, "- ${item(first, st.i)}") }
        } else {
            { i: st.i, j: st.j + 1, out: List.append(st.out, "+ ${item(second, st.j)}") }
        }
    })
    walked.out
}

lines : Model -> List(Str)
lines = |model| match model.mode {
    1 => List.concat(["Draft, ${plural(List.len(model.draft), "line")}, ${plural(byte_count(model.draft), "byte")}"], numbered(model.draft))
    2 => {
        shown = List.keep_if(model.snippets, |snip| live(model, snip))
        if List.is_empty(shown) {
            ["No live snippets."]
        } else {
            List.map(shown, |snip| "${short(snip.hash)}  ${snip.lang}  ${plural(List.len(snip.text), "line")}  ${lease(snip)}")
        }
    }
    3 => {
        snip = find(model, model.a)
        if !live(model, snip) {
            [gone(snip)]
        } else {
            header = [
                "sha256 ${snip.hash}",
                "${snip.lang}, ${plural(List.len(snip.text), "line")}, ${plural(byte_count(snip.text), "byte")}, stored at minute ${snip.at.to_str()}, ${lease(snip)}",
            ]
            List.concat(header, numbered(snip.text))
        }
    }
    4 => {
        snip = find(model, model.a)
        if live(model, snip) { snip.text } else { [gone(snip)] }
    }
    5 => {
        left = find(model, model.a)
        right = find(model, model.b)
        if !live(model, left) {
            [gone(left)]
        } else if !live(model, right) {
            [gone(right)]
        } else {
            List.concat(["--- ${short(left.hash)}", "+++ ${short(right.hash)}"], diff_lines(left.text, right.text))
        }
    }
    _ => []
}

# --- commands --------------------------------------------------------------------------

first_word : Str -> Str
first_word = |entry| Str.from_utf8_lossy(List.take_first(Str.to_utf8(entry), word_end(entry)))

word_end : Str -> U64
word_end = |entry| {
    found = List.fold(Str.to_utf8(entry), { at: 0, done: Bool.False }, |st, b| if st.done or b == 32 or b == 9 { { at: st.at, done: Bool.True } } else { { at: st.at + 1, done: Bool.False } })
    found.at
}

is_view : Str -> Bool
is_view = |word| word == "get" or word == "raw" or word == "diff" or word == "list" or word == "draft"

## Adds an accepted command to the log, merging waits and keeping only the
## latest of a run of view commands.
logged : Model, Str -> List(Str)
logged = |model, entry| {
    word = first_word(entry)
    previous = List.last(model.log) ?? ""
    before = first_word(previous)
    kept = List.drop_last(model.log, 1)
    if word == "wait" and before == "wait" {
        earlier = match parse_count(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(previous), 5))) {
            Count(n) => n
            NotCount => 0
        }
        added = match parse_count(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(entry), 5))) {
            Count(n) => n
            NotCount => 0
        }
        List.append(kept, "wait ${(earlier + added).to_str()}")
    } else if is_view(word) and is_view(before) {
        List.append(kept, entry)
    } else {
        List.append(model.log, entry)
    }
}

PasteOptions : { lang : Str, ttl : U64, has_lang : Bool, has_ttl : Bool, problem : Str }

paste_usage = "Use paste, paste lang rust, paste ttl 60 or both."

paste_options : List(Str) -> PasteOptions
paste_options = |words| {
    start = { lang: "text", ttl: 0, has_lang: Bool.False, has_ttl: Bool.False, problem: "" }
    pairs = List.len(words) / 2
    List.fold(seq(pairs), start, |opts, p| {
        key = lower(Commands.arg(words, 1 + p * 2))
        value = Commands.arg(words, 2 + p * 2)
        if opts.problem != "" {
            opts
        } else if key == "lang" and !opts.has_lang {
            name = lower(value)
            if is_lang(name) { { ..opts, lang: name, has_lang: Bool.True } } else { { ..opts, problem: "A language name is 1 to 16 letters, digits or + # . -" } }
        } else if key == "ttl" and !opts.has_ttl {
            minutes = match parse_count(value) {
                Count(n) => n
                NotCount => 0
            }
            if minutes >= 1 and minutes <= ttl_max { { ..opts, ttl: minutes, has_ttl: Bool.True } } else { { ..opts, problem: "A lease runs 1 to ${ttl_max.to_str()} minutes." } }
        } else {
            { ..opts, problem: paste_usage }
        }
    })
}

paste : Model, List(Str) -> Model
paste = |model, words| {
    opts = paste_options(words)
    if List.len(words) % 2 == 0 {
        Commands.fail(model, paste_usage)
    } else if opts.problem != "" {
        Commands.fail(model, opts.problem)
    } else if List.is_empty(model.draft) {
        Commands.fail(model, "Nothing to paste. Add text with line <text> first.")
    } else {
        hash = text_hash(model.draft)
        old = find(model, hash)
        lang_part = if opts.has_lang { " lang ${opts.lang}" } else { "" }
        ttl_part = if opts.has_ttl { " ttl ${opts.ttl.to_str()}" } else { "" }
        entry = "paste${lang_part}${ttl_part}"
        known = old.hash != ""
        if known and live(model, old) {
            { ..model, draft: [], mode: 3, a: hash, log: logged(model, entry), ok: Bool.True, message: "Already stored as ${short(hash)}; the same text always gets the same hash." }
        } else if live_count(model) >= live_max {
            Commands.fail(model, "The pastebin holds ${live_max.to_str()} live snippets. Wait for a lease to end, or reset.")
        } else {
            snip = { hash, text: model.draft, lang: opts.lang, at: model.clock, ttl: opts.ttl }
            kept = List.keep_if(model.snippets, |other| other.hash != hash)
            message = if known { "Stored ${short(hash)} again with a new lease." } else { "Stored ${short(hash)}. Fetch it with get ${short(hash)} or raw ${short(hash)}." }
            { ..model, draft: [], snippets: List.append(kept, snip), mode: 3, a: hash, log: logged(model, entry), ok: Bool.True, message }
        }
    }
}

add_line : Model, Str -> Model
add_line = |model, raw| {
    bytes = line_text(raw)
    text = Str.from_utf8_lossy(bytes)
    if !printable(bytes) {
        Commands.fail(model, "Snippets hold printable text and tabs only.")
    } else if List.len(model.draft) >= draft_max {
        Commands.fail(model, "A snippet holds at most ${draft_max.to_str()} lines. Enter paste to store this one.")
    } else {
        { ..model, draft: List.append(model.draft, text), mode: 1, log: logged(model, "line ${text}"), ok: Bool.True, message: draft_message }
    }
}

apply : Model, List(Str), Str -> Model
apply = |model, words, raw| {
    command = lower(Commands.arg(words, 0))
    count = List.len(words)
    if command == "line" {
        add_line(model, raw)
    } else if command == "draft" and count == 1 {
        { ..model, mode: 1, log: logged(model, "draft"), ok: Bool.True, message: draft_message }
    } else if command == "clear" and count == 1 {
        if List.is_empty(model.draft) {
            Commands.fail(model, "The draft is already empty.")
        } else {
            { ..model, draft: [], mode: 1, log: logged(model, "clear"), ok: Bool.True, message: "Cleared the draft." }
        }
    } else if command == "paste" {
        paste(model, words)
    } else if (command == "get" or command == "raw") and count == 2 {
        word = Commands.arg(words, 1)
        match resolve(model, word) {
            Problem(text) => Commands.fail(model, text)
            Found(snip) => {
                mode = if command == "get" { 3 } else { 4 }
                message = if command == "get" { "Enter raw with the hash for the exact text." } else { "The exact stored text, byte for byte." }
                { ..model, mode, a: snip.hash, log: logged(model, "${command} ${lower(word)}"), ok: Bool.True, message }
            }
        }
    } else if command == "diff" and count == 3 {
        one = Commands.arg(words, 1)
        two = Commands.arg(words, 2)
        match resolve(model, one) {
            Problem(text) => Commands.fail(model, text)
            Found(left) => match resolve(model, two) {
                Problem(text) => Commands.fail(model, text)
                Found(right) => {
                    same = List.all(diff_lines(left.text, right.text), |row| Str.starts_with(row, "  "))
                    message = if same { "No differences." } else { "Lines starting - are only in the first snippet, + only in the second." }
                    { ..model, mode: 5, a: left.hash, b: right.hash, log: logged(model, "diff ${lower(one)} ${lower(two)}"), ok: Bool.True, message }
                }
            }
        }
    } else if command == "list" and count == 1 {
        { ..model, mode: 2, log: logged(model, "list"), ok: Bool.True, message: "Minute ${model.clock.to_str()}: ${plural(live_count(model), "live snippet")}." }
    } else if command == "wait" and count == 2 {
        minutes = match parse_count(Commands.arg(words, 1)) {
            Count(n) => n
            NotCount => 0
        }
        if minutes < 1 or minutes > wait_max {
            Commands.fail(model, "Wait 1 to ${wait_max.to_str()} minutes.")
        } else {
            later = { ..model, clock: model.clock + minutes, log: logged(model, "wait ${minutes.to_str()}"), ok: Bool.True }
            alive = live_count(later)
            dead = List.len(later.snippets) - alive
            { ..later, message: "Minute ${later.clock.to_str()}: ${plural(alive, "live snippet")}, ${dead.to_str()} gone." }
        }
    } else {
        Commands.fail(model, more)
    }
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| Str.join_with(model.log, "\n")

known_word : Str -> Bool
known_word = |word| is_view(word) or word == "line" or word == "paste" or word == "wait" or word == "clear"

## Replays the logged commands; any refused or unknown command restores the
## empty pastebin.
restore_body : Str -> Model
restore_body = |text| {
    if text == "" {
        init(0)
    } else {
        replayed = List.fold(Str.split_on(text, "\n"), { model: init(0), good: Bool.True }, |st, entry| {
            if !st.good or !known_word(first_word(entry)) {
                { model: st.model, good: Bool.False }
            } else {
                next = update(st.model, 1, entry)
                { model: next, good: next.ok }
            }
        })
        if replayed.good { replayed.model } else { init(0) }
    }
}

# --- tests -----------------------------------------------------------------------------

run : List(Str) -> Model
run = |commands| List.fold(commands, init(0), |m, command| update(m, 1, command))

hash_of : Str -> Str
hash_of = |text| sha256(Str.to_utf8(text))

# Published SHA-256 test vectors (FIPS 180-4 examples) and padding edges.
expect hash_of("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect hash_of("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect hash_of("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
expect hash_of(Str.repeat("a", 55)) == "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"
expect hash_of(Str.repeat("a", 56)) == "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a"
expect hash_of(Str.repeat("a", 64)) == "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
expect hash_of("héllo ✓") == "5657cdef8a85a584e0e961e6f8247cf5d3f8ed21496ed6fdbcfd43a761e94245"
# The worked example: the fixture snippet is stored under its hash with a lease.
expect lines(example(init(0))) == [
    "sha256 7144754e4118d67021af3214bbec474422a99bc10f5e531c21f712e9aa49c4ed",
    "rust, 3 lines, 36 bytes, stored at minute 0, lease ends at minute 60",
    "  1 | fn main() {",
    "  2 |     println!(\"hello\");",
    "  3 | }",
]
expect update(init(0), 1, "example") == example(init(0))
expect lines(update(example(init(0)), 1, "raw 7144754e")) == ["fn main() {", "    println!(\"hello\");", "}"]
expect {
    late = update(update(example(init(0)), 1, "wait 60"), 1, "raw 7144")
    !late.ok and late.message == "Snippet 7144754e4118 is gone: its lease ended at minute 60." and lines(late) == ["Snippet 7144754e4118 is gone: its lease ended at minute 60."]
}
expect update(update(example(init(0)), 1, "wait 59"), 1, "raw 7144").ok
expect lines(run(["line a", "line b", "paste"])) == ["sha256 7e18f737311b2dc3b2f269dd78396b0351f14fb66efa879f768cb23181883c78", "text, 2 lines, 3 bytes, stored at minute 0, no lease", "  1 | a", "  2 | b"]
# Spaces, tabs and empty lines are kept exactly.
expect lines(run(["line   two leading", "line", "line\ttab first", "line trailing  ", "draft"])) == ["Draft, 4 lines, 35 bytes", "  1 |   two leading", "  2 |", "  3 | tab first", "  4 | trailing  "]
expect run(["  LINE x\r\n"]).draft == ["x"]
# Pasting the same text again finds the same hash.
expect {
    m = run(["line a", "paste", "line a", "paste lang txt"])
    m.ok and List.len(m.snippets) == 1 and m.message == "Already stored as ca978112ca1b; the same text always gets the same hash."
}
expect {
    m = run(["line a", "paste ttl 5", "wait 5", "line a", "paste ttl 10"])
    m.message == "Stored ca978112ca1b again with a new lease." and lines(m) == ["sha256 ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb", "text, 1 line, 1 byte, stored at minute 5, lease ends at minute 15", "  1 | a"]
}
expect lines(run(["line a", "line b", "line c", "paste", "line a", "line x", "line c", "line d", "paste", "diff ea7f c657"])) == ["--- ea7fb08b7a2d", "+++ c657eafa72ee", "  a", "- b", "+ x", "  c", "+ d"]
expect lines(run(["line a", "line b", "line c", "paste", "line a", "line x", "line c", "line d", "paste", "list"])) == ["ea7fb08b7a2d  text  3 lines  no lease", "c657eafa72ee  text  4 lines  no lease"]
expect lines(run(["wait 3", "wait 4", "list"])) == ["No live snippets."] and run(["wait 3", "wait 4", "list"]).log == ["wait 7", "list"]
expect run(["line a", "paste", "get ca97", "raw ca97", "list"]).log == ["line a", "paste", "list"]
# Mistakes leave the state alone and say what to fix.
expect !update(init(0), 1, "paste").ok
expect !run(["line a", "paste ttl 0"]).ok and !run(["line a", "paste ttl 10081"]).ok and !run(["line a", "paste lang"]).ok
expect !run(["line a", "paste lang a/b"]).ok and !run(["line a", "paste ttl 5 ttl 6"]).ok and !run(["line a", "paste color red"]).ok
expect !run(["line a", "paste", "get ca9"]).ok and !run(["line a", "paste", "get beef"]).ok and !run(["line a", "paste", "get zzzz"]).ok
expect !run(["line ${Str.from_utf8_lossy([7])}bell"]).ok and !update(init(0), 1, "wait 0").ok and !update(init(0), 1, "clear").ok
expect !update(init(0), 1, "fetch").ok and !update(init(0), 1, "").ok and update(init(0), 1, "help").ok
expect List.len(List.fold(seq(50), init(0), |m, _i| update(m, 1, "line x")).draft) == 50 and !update(List.fold(seq(50), init(0), |m, _i| update(m, 1, "line x")), 1, "line y").ok
expect {
    full = List.fold(seq(20), init(0), |m, i| update(update(m, 1, "line ${i.to_str()}"), 1, "paste"))
    over = update(update(full, 1, "line 20"), 1, "paste")
    live_count(full) == 20 and !over.ok and over.snippets == full.snippets
}
# Snapshots replay the logged commands; a diff selection is not logged.
expect {
    m = run(["line a", "line b", "paste ttl 30", "line a", "line c", "paste lang md", "wait 10", "diff 7e18 9e58", "list"])
    restored = restore_body(snapshot_body(m))
    m.log == ["line a", "line b", "paste ttl 30", "line a", "line c", "paste lang md", "wait 10", "list"] and lines(m) == ["7e18f737311b  text  2 lines  lease ends at minute 30", "9e58d7137c65  md  2 lines  no lease"] and restored == run(m.log) and lines(restored) == lines(m)
}
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body("") == init(0) and restore_body("get beef") == init(0) and restore_body("help") == init(0) and restore_body("line a\nbogus") == init(0)
expect Str.contains(view(example(init(0))), "Pastebin & Snippet Share") and Str.contains(records(example(init(0))), "7144754e4118") and Str.contains(stdio_view(example(init(0))), "fn main()")
