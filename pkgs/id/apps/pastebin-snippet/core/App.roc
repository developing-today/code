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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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
## accepted commands, which are the snapshot. The arcade challenge overlays
## the tool: `game` is 0 off, 1 playing, 2 won and 3 lost; `round` is 1 to 5
## while playing, `level` rises on `next` after a win, and `hinted` records
## whether this round's paid hint was bought. `seed_off` (from the init seed),
## `runs` and `variant` rotate each fresh run's numbers and answer positions
## so a restart/quit/reset cannot replay a memorised or oracle-eliminated
## question; `faults` counts this run's wrong guesses plus bought hints for
## the S-F grade, `start_score` is the score the run began with, and
## `pending`/`has_pending` carry a snapshot-encoded variant into `restore`
## only (never set by a typed command).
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
    game : U64,
    round : U64,
    score : U64,
    lives : U64,
    level : U64,
    wrong : U64,
    hinted : Bool,
    seed_off : U64,
    runs : U64,
    variant : U64,
    faults : U64,
    start_score : U64,
    pending : U64,
    has_pending : Bool,
}

title = "Pastebin & Snippet Share"
app_id = "pastebin-snippet"
help = "Add text with line <text>, then paste to store it under its SHA-256 hash. Try example. Or challenge for the arcade game."
more = "Commands: line <text>, draft, clear, paste [lang <name>] [ttl <minutes>], get <hash>, raw <hash>, diff <hash> <hash>, list, wait <minutes>. Arcade: challenge, guess <number>, hint, next, restart, quit."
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
init = |seed| { clock: 0, draft: [], snippets: [], mode: 0, a: "", b: "", log: [], message: help, ok: Bool.True, game: 0, round: 0, score: 0, lives: 0, level: 0, wrong: 0, hinted: Bool.False, seed_off: seed % 89, runs: 0, variant: 0, faults: 0, start_score: 0, pending: 0, has_pending: Bool.False }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 200 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "${more} ${help}" }
    Reset => { ..init(0), seed_off: model.seed_off, runs: model.runs, variant: model.variant }
    Example => if model.game != 0 { Commands.fail(model, "ERROR: The pastebin is locked during the challenge. Enter quit to leave it first; reset abandons the run.") } else { example(model) }
    Submit(words) => apply(model, words, raw)
}

example_commands : List(Str)
example_commands = ["line fn main() {", "line     println!(\"hello\");", "line }", "paste lang rust ttl 60"]

example : Model -> Model
example = |model| List.fold(example_commands, { ..init(0), seed_off: model.seed_off, runs: model.runs, variant: model.variant }, |m, command| update(m, 1, command))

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
lines = |model| if model.game != 0 { challenge_lines(model) } else match model.mode {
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
    _ => [
        "Arcade challenge: Lease Runner. GOAL: recover 5 snippets over 5 escalating rounds. DANGER: wrong guesses cost score and integrity; 3 wrong ends the run.",
        "Buttons: challenge | example | help",
    ]
}

# --- arcade challenge: Lease Runner ----------------------------------------------------
##
## Five escalating rounds about leases, bytes, diffs, expiry order and the
## 20-snippet cap. The tool is locked while a run is live, so paste/get/raw
## cannot be used as an oracle for an answer, and the correct option is never
## named in the view or in a hint. A run starts with 50 score; a correct
## guess pays the round's points, a wrong guess costs 25 score and 1 of 3
## integrity, and losing all integrity loses the run. One hint per round
## costs score and is refused when the score cannot pay it. Restart resets
## the score and rotates the question variant (seeded at init, advanced on
## every restart and re-entry, preserved across reset/example), so neither
## score nor an eliminated/memorised answer can be farmed; `next` after a
## win carries the score into a harder level (bigger points, hint cost and
## wrong-guess penalty). Faults (wrong guesses + hints) set an S-C win
## grade; a loss grades D/E/F by the round reached. Every accepted move is
## logged, fresh starts with a non-zero variant as `challenge#N` /
## `restart#N` / `next#N`, so a snapshot can only replay moves actually
## made: a forged snapshot cannot inject score (a forged variant is a
## reachable seeded/restarted state and still has to be played), legacy
## plain entries replay their original variant, and any refused move in a
## snapshot restores the empty pastebin (see `restore`).

Question : { prompt : List(Str), options : List(Str), answer : U64, hint : Str, points : U64 }

hint_cost : Model -> U64
hint_cost = |model| 25 + 5 * (if model.level == 0 { 1 } else { model.level })

wrong_cost : Model -> U64
wrong_cost = |model| 20 + 5 * (if model.level == 0 { 1 } else { model.level })

## S-C for a win by faults, D-F for a loss by round reached; while playing
## this is the win grade still on pace.
grade : Model -> Str
grade = |model| if model.game == 3 {
    if model.round >= 4 { "D" } else if model.round >= 2 { "E" } else { "F" }
} else if model.faults == 0 {
    "S"
} else if model.faults <= 1 {
    "A"
} else if model.faults <= 2 {
    "B"
} else {
    "C"
}

make_question : List(Str), List(Str), Str, U64, U64 -> Question
make_question = |prompt, base, hint, points, shift| {
    count = List.len(base)
    turn = if count == 0 { 0 } else { shift % count }
    options = List.concat(List.drop_first(base, turn), List.take_first(base, turn))
    answer = if turn == 0 { 1 } else { count - turn + 1 }
    { prompt, options, answer, hint, points }
}

numbers : List(U64) -> List(Str)
numbers = |values| List.map(values, |n| n.to_str())

question : Model -> Question
question = |model| {
    v = ((if model.level == 0 { 0 } else { model.level - 1 }) + model.variant) % 4
    bonus = if model.level <= 1 { 0 } else { (model.level - 1) * 25 }
    shift = model.round + v + model.variant
    match model.round {
        1 => {
            stored = 5 + v * 3
            elapsed = 31 + (v * 6 + model.variant) % 20
            remaining = 60 - elapsed
            prompt = [
                "A snippet was stored at minute ${stored.to_str()} with a 60-minute lease. It is now minute ${(stored + elapsed).to_str()}.",
                "How many minutes of lease remain?",
            ]
            make_question(prompt, numbers([remaining, elapsed, 60]), "The lease ends at stored minute + 60; subtract the current minute.", 100 + bonus, shift)
        }
        2 => {
            bytes = 10 + (v + model.variant) % 9
            filler = Str.repeat("x", bytes - 6)
            prompt = [
                "Snippet lines:",
                "  paste",
                "  ${filler}",
                "How many bytes is the stored text, lines joined by one newline, no trailing newline?",
            ]
            make_question(prompt, numbers([bytes, bytes + 1, bytes - 1, bytes + 4]), "Count both lines, then add exactly one byte for the joining newline.", 150 + bonus, shift)
        }
        3 => {
            total = 5 + (v + model.variant) % 6
            added = 2 + (v + model.variant) % 4
            answer = total - 2 + added
            rows = List.concat(
                List.concat(
                    List.map(seq(total - 2), |i| "  keep${(i + 1).to_str()}"),
                    List.map(seq(2), |i| "- old${(i + 1).to_str()}"),
                ),
                List.map(seq(added), |i| "+ new${(i + 1).to_str()}"),
            )
            prompt = List.concat(
                List.concat(["Diff from a ${total.to_str()}-line snippet to a second snippet:"], rows),
                ["How many lines does the second snippet have?"],
            )
            make_question(prompt, numbers([answer, answer + 2, answer - 2, added]), "Start from the first count, subtract the - lines, add the + lines; space lines stay.", 200 + bonus, shift)
        }
        4 => {
            names = ["alpha", "bravo", "charlie", "delta"]
            stored_at = [12, 4, 30, 0]
            leases = [48 + model.variant % 5, 51, 31 + model.variant % 3, 70]
            rows = List.map_with_index(names, |name, i| {
                at = (List.get(stored_at, i) ?? 0) + v * 2
                ttl = List.get(leases, i) ?? 0
                "${name}: stored at minute ${at.to_str()}, lease ${ttl.to_str()} minutes"
            })
            prompt = List.concat(rows, ["Which snippet's lease ends first?"])
            make_question(prompt, ["bravo", "alpha", "charlie", "delta"], "Add stored minute + lease for each snippet and take the smallest end minute.", 250 + bonus, shift)
        }
        _ => {
            wait = 8 + (v * 3 + model.variant) % 10
            room = 1 + wait / 3
            offsets = Str.join_with(numbers(List.map(seq(5), |i| 3 + i * 3)), ", ")
            prompt = [
                "DANGER: the pastebin holds 19 live snippets and the cap is 20.",
                "Five leases end in ${offsets} minutes; the rest have no lease. You wait ${wait.to_str()} minutes.",
                "How many new snippets can you then paste before hitting the cap?",
            ]
            make_question(prompt, numbers([room, room + 2, room - 2, 20, room + 1]), "Count leases ending at or before the wait, subtract them from 19, then measure the room up to 20.", 400 + bonus, shift)
        }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.game == 2 {
        [
            "ARCADE CHALLENGE - Lease Runner, level ${model.level.to_str()}: YOU WIN",
            "GOAL complete: all 5 snippets recovered. Final score ${model.score.to_str()} (run started at ${model.start_score.to_str()}), integrity ${model.lives.to_str()}/3, faults ${model.faults.to_str()}. Grade: ${grade(model)}",
            "DANGER: cleared for this level; next raises points, hint cost and the wrong-guess penalty.",
            if model.level >= 20 { "Buttons: restart | quit" } else { "Buttons: next | restart | quit" },
            if model.level >= 20 { "Text commands work the same: restart to replay this level from 50, quit to unlock the pastebin." } else { "Text commands work the same: next for a harder level (score carries), restart to replay this level from 50, quit to unlock the pastebin." },
        ]
    } else if model.game == 3 {
        [
            "ARCADE CHALLENGE - Lease Runner, level ${model.level.to_str()}: GAME OVER",
            "GOAL failed: integrity ran out in round ${model.round.to_str()}/5. Final score ${model.score.to_str()}, faults ${model.faults.to_str()}. Grade: ${grade(model)}. The answer stays sealed.",
            "DANGER: integrity 0/3 - restart rotates to fresh numbers, so eliminated options do not carry over.",
            "Buttons: restart | quit",
            "Text commands work the same: restart to replay this level from 50, quit to unlock the pastebin.",
        ]
    } else {
        q = question(model)
        danger = if model.lives <= 1 {
            "DANGER: one integrity left - one more wrong guess loses the run."
        } else if model.round == 5 {
            "DANGER: final round - the last lease is about to end."
        } else {
            "DANGER: wrong guess costs ${wrong_cost(model).to_str()} score and 1 integrity; hint costs ${hint_cost(model).to_str()}."
        }
        head = [
            "ARCADE CHALLENGE - Lease Runner, level ${model.level.to_str()}",
            "GOAL: recover all 5 snippets by answering each round before integrity runs out.",
            "Round ${model.round.to_str()}/5  Score ${model.score.to_str()}  Integrity ${model.lives.to_str()}/3  Hint cost ${hint_cost(model).to_str()}  Faults ${model.faults.to_str()}  Grade pace ${grade(model)}",
            danger,
        ]
        options = List.map_with_index(q.options, |option, i| "${(i + 1).to_str()}) ${option}")
        extras = if model.hinted or model.score < hint_cost(model) { ["restart", "quit"] } else { ["hint", "restart", "quit"] }
        buttons = Str.join_with(List.concat(List.map(seq(List.len(q.options)), |i| "guess ${(i + 1).to_str()}"), extras), " | ")
        tail = List.concat(
            if model.hinted { ["Hint bought: ${q.hint}"] } else { [] },
            ["Buttons: ${buttons}", "Text: guess <number> takes the same path as the buttons."],
        )
        List.concat(List.concat(head, q.prompt), List.concat(options, tail))
    }
}

is_game_command : Str -> Bool
is_game_command = |word| word == "challenge" or word == "guess" or word == "hint" or word == "next" or word == "restart" or word == "quit"

is_tool_command : Str -> Bool
is_tool_command = |word| word == "line" or word == "draft" or word == "clear" or word == "paste" or word == "get" or word == "raw" or word == "diff" or word == "list" or word == "wait"

fresh_run : Model, U64, U64, Str, U64, Str -> Model
fresh_run = |model, level, score, base, variant, message| {
    entry = if variant == 0 { base } else { "${base}#${variant.to_str()}" }
    { ..model, game: 1, round: 1, score, lives: 3, level, wrong: 0, hinted: Bool.False, runs: model.runs + 1, variant, faults: 0, start_score: score, pending: 0, has_pending: Bool.False, log: logged(model, entry), ok: Bool.True, message }
}

challenge_apply : Model, Str, List(Str) -> Model
challenge_apply = |model, command, words| {
    count = List.len(words)
    level = if model.level == 0 { 1 } else { model.level }
    if command == "challenge" {
        if count != 1 {
            Commands.fail(model, "ERROR: Use challenge on its own to start Lease Runner.")
        } else if model.game != 0 {
            Commands.fail(model, "ERROR: A run is already live. Use guess <number>, hint, restart or quit.")
        } else {
            fresh_run(model, level, 50, "challenge", if model.has_pending { model.pending } else if model.runs == 0 { model.seed_off } else { model.variant + 1 }, "Lease Runner level ${level.to_str()}: recover all 5 snippets. Round 1 of 5 - guess the option number.")
        }
    } else if command == "guess" {
        if model.game == 0 {
            Commands.fail(model, "ERROR: No run is live. Enter challenge to start Lease Runner.")
        } else if model.game != 1 {
            Commands.fail(model, "ERROR: The run is over. Use next (after a win), restart or quit.")
        } else {
            q = question(model)
            pick = if count == 2 {
                match parse_count(Commands.arg(words, 1)) {
                    Count(n) => n
                    NotCount => 0
                }
            } else {
                0
            }
            if pick < 1 or pick > List.len(q.options) {
                Commands.fail(model, "ERROR: Invalid guess: give a whole option number from 1 to ${List.len(q.options).to_str()}, e.g. guess 1. No integrity lost.")
            } else if pick == q.answer {
                won = model.round >= 5
                message = if won {
                    "Correct (+${q.points.to_str()}). All 5 snippets recovered - YOU WIN with ${(model.score + q.points).to_str()}, grade ${grade({ ..model, game: 2 })}. Enter next, restart or quit."
                } else {
                    "Correct (+${q.points.to_str()}). Snippet recovered; round ${(model.round + 1).to_str()} of 5."
                }
                {
                    ..model,
                    game: if won { 2 } else { 1 },
                    round: if won { 5 } else { model.round + 1 },
                    score: model.score + q.points,
                    wrong: 0,
                    hinted: Bool.False,
                    log: logged(model, "guess ${pick.to_str()}"),
                    ok: Bool.True,
                    message,
                }
            } else {
                lives = if model.lives == 0 { 0 } else { model.lives - 1 }
                penalty = wrong_cost(model)
                score = if model.score >= penalty { model.score - penalty } else { 0 }
                message = if lives == 0 {
                    "Wrong (-${penalty.to_str()}, integrity 0/3). GAME OVER in round ${model.round.to_str()}, grade ${grade({ ..model, game: 3 })}; the answer stays sealed. Enter restart or quit."
                } else if lives == 1 {
                    "Wrong (-${penalty.to_str()}, integrity 1/3). DANGER: one more wrong guess loses the run."
                } else {
                    "Wrong (-${penalty.to_str()}, integrity ${lives.to_str()}/3). The lease ticks on - guess again, or buy a hint."
                }
                {
                    ..model,
                    game: if lives == 0 { 3 } else { 1 },
                    score,
                    lives,
                    wrong: model.wrong + 1,
                    faults: model.faults + 1,
                    log: logged(model, "guess ${pick.to_str()}"),
                    ok: Bool.True,
                    message,
                }
            }
        }
    } else if command == "hint" {
        if model.game != 1 or count != 1 {
            Commands.fail(model, "ERROR: Use hint on its own during a live round; it costs score.")
        } else if model.hinted {
            Commands.fail(model, "ERROR: This round's hint is already bought and shown. One hint per round.")
        } else if model.score < hint_cost(model) {
            Commands.fail(model, "ERROR: A hint costs ${hint_cost(model).to_str()} but your score is ${model.score.to_str()}; hints are never free. Earn score with a correct guess first.")
        } else {
            q = question(model)
            {
                ..model,
                score: model.score - hint_cost(model),
                faults: model.faults + 1,
                hinted: Bool.True,
                log: logged(model, "hint"),
                ok: Bool.True,
                message: "Hint (-${hint_cost(model).to_str()}): ${q.hint}",
            }
        }
    } else if command == "next" {
        if count != 1 {
            Commands.fail(model, "ERROR: Use next on its own after a win.")
        } else if model.game != 2 {
            Commands.fail(model, "ERROR: next is only for after a win. Finish the run, or use restart or quit.")
        } else if level >= 20 {
            Commands.fail(model, "ERROR: Level 20 is the top of Lease Runner. Use restart or quit.")
        } else {
            fresh_run(model, level + 1, model.score, "next", if model.has_pending { model.pending } else { model.variant }, "Lease Runner level ${(level + 1).to_str()}: score ${model.score.to_str()} carries over, numbers shift, hints cost more. Round 1 of 5.")
        }
    } else if command == "restart" {
        if count != 1 {
            Commands.fail(model, "ERROR: Use restart on its own to replay this level from 50.")
        } else if model.game == 0 {
            Commands.fail(model, "ERROR: No run to restart. Enter challenge to start, or reset for the tool.")
        } else {
            fresh_run(model, level, 50, "restart", if model.has_pending { model.pending } else { model.variant + 1 }, "Lease Runner level ${level.to_str()} restarted from 50 with fresh numbers; the old score is gone. Round 1 of 5.")
        }
    } else if command == "quit" {
        if count != 1 {
            Commands.fail(model, "ERROR: Use quit on its own to leave the challenge.")
        } else if model.game == 0 {
            Commands.fail(model, "ERROR: You are not in the challenge; the pastebin is already unlocked.")
        } else {
            {
                ..model,
                game: 0,
                round: 0,
                lives: 0,
                wrong: 0,
                hinted: Bool.False,
                log: logged(model, "quit"),
                ok: Bool.True,
                message: "Left Lease Runner at level ${level.to_str()} with score ${model.score.to_str()}. The pastebin is unlocked; challenge starts a fresh run.",
            }
        }
    } else if is_tool_command(command) {
        Commands.fail(model, "ERROR: The pastebin is locked during the challenge, so ${command} cannot check an answer. Enter quit to unlock it; your snippets and draft are kept.")
    } else {
        Commands.fail(model, "ERROR: Unknown challenge command. Use guess <number>, hint, next, restart or quit.")
    }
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
    if is_game_command(command) or model.game != 0 {
        challenge_apply(model, command, words)
    } else if command == "line" {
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
        Commands.fail(model, "ERROR: ${more}")
    }
}

snapshot : Model -> Str
snapshot = |model| Str.join_with(model.log, "\n")

known_word : Str -> Bool
known_word = |word| is_view(word) or is_game_command(word) or word == "line" or word == "paste" or word == "wait" or word == "clear"

## Replays the logged commands; any refused or unknown command restores the
## empty pastebin. A fresh-start entry may carry its variant as
## `challenge#N` / `restart#N` / `next#N` (N capped, and only on those
## commands); a legacy plain entry replays the variant it originally had,
## so old snapshots restore to the same questions. Typed commands never
## accept the `#N` form - it exists only in snapshots, and a forged N is
## just a reachable seeded/restarted variant that still has to be played.
restore : Str -> Model
restore = |text| {
    if text == "" {
        init(0)
    } else {
        replayed = List.fold(Str.split_on(text, "\n"), { model: init(0), good: Bool.True }, |st, entry| {
            parts = Str.split_on(entry, "#")
            base = List.first(parts) ?? ""
            word = first_word(base)
            fresh = word == "challenge" or word == "restart" or word == "next"
            fresh_entry = fresh and (entry == word or (List.len(parts) == 2 and base == word))
            encoded = if !fresh_entry {
                { ok: Bool.True, variant: 0 }
            } else if List.len(parts) == 1 {
                { ok: Bool.True, variant: if word == "challenge" and st.model.runs == 0 { 0 } else { st.model.variant } }
            } else if List.len(parts) == 2 {
                match parse_count(List.get(parts, 1) ?? "") {
                    Count(n) => { ok: n <= 1000000, variant: n }
                    NotCount => { ok: Bool.False, variant: 0 }
                }
            } else {
                { ok: Bool.False, variant: 0 }
            }
            if !st.good or !encoded.ok or !known_word(word) {
                { model: st.model, good: Bool.False }
            } else {
                seeded = if fresh_entry { { ..st.model, seed_off: if word == "challenge" and st.model.runs == 0 { encoded.variant } else { st.model.seed_off }, pending: encoded.variant, has_pending: Bool.True } } else { st.model }
                # Only a fresh-start entry carries a `#N` variant; any other
                # entry replays whole, since a pasted line may hold a `#`.
                next = update(seeded, 1, if fresh_entry { base } else { entry })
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

## A paste line holding `#` restores whole, not cut at the `#`.
expect {
    pasted = run(["line a#b # c", "paste"])
    snapshot(restore(snapshot(pasted))) == snapshot(pasted) and Str.contains(snapshot(pasted), "a#b # c")
}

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
    restored = restore(snapshot(m))
    m.log == ["line a", "line b", "paste ttl 30", "line a", "line c", "paste lang md", "wait 10", "list"] and lines(m) == ["7e18f737311b  text  2 lines  lease ends at minute 30", "9e58d7137c65  md  2 lines  no lease"] and restored == run(m.log) and lines(restored) == lines(m)
}
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("") == init(0) and restore("get beef") == init(0) and restore("help") == init(0) and restore("line a\nbogus") == init(0)
expect Str.contains(view(example(init(0))), "Pastebin & Snippet Share") and Str.contains(records(example(init(0))), "7144754e4118") and Str.contains(stdio_view(example(init(0))), "fn main()")
# Arcade challenge: a full win, then next carries the score into level 2.
expect {
    won = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1"])
    won.game == 2 and won.score == 1150 and won.lives == 3 and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Buttons: next | restart | quit")
        and restore(snapshot(won)) == won
}
expect {
    level2 = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1", "next"])
    level2.game == 1 and level2.level == 2 and level2.round == 1 and level2.score == 1150
        and update(level2, 1, "guess 2").round == 2
        and run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1", "restart"]).score == 50
}
# A full loss: three wrong guesses spend all integrity, DANGER shows at one.
expect {
    hurt = run(["challenge", "guess 1", "guess 1"])
    lost = update(hurt, 1, "guess 1")
    Str.contains(hurt.message, "DANGER") and Str.contains(view(hurt), "DANGER")
        and lost.game == 3 and lost.lives == 0 and lost.score == 0
        and Str.contains(view(lost), "GAME OVER") and Str.contains(view(lost), "Buttons: restart | quit")
        and !update(lost, 1, "next").ok and update(lost, 1, "restart").game == 1
}
# Goal, status and the verbatim Buttons row are declared; round 5 escalates.
expect {
    start = run(["challenge"])
    final = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1"])
    Str.contains(view(start), "GOAL: recover all 5 snippets")
        and Str.contains(view(start), "Round 1/5  Score 50  Integrity 3/3")
        and Str.contains(view(start), "Buttons: guess 1 | guess 2 | guess 3 | hint | restart | quit")
        and final.round == 5 and Str.contains(view(final), "guess 5") and Str.contains(view(final), "DANGER: final round")
}
# Hints cost score, once per round, and are refused when the score cannot pay.
expect {
    hinted = run(["challenge", "hint"])
    broke = run(["challenge", "guess 1", "guess 1"])
    hinted.score == 20 and hinted.hinted and !update(hinted, 1, "hint").ok
        and broke.score == 0 and !broke.hinted and !update(broke, 1, "hint").ok and update(broke, 1, "hint").score == 0
}
# Invalid input and the locked tool give feedback and change nothing.
expect {
    start = run(["challenge"])
    !update(start, 1, "guess 0").ok and !update(start, 1, "guess 9").ok and !update(start, 1, "guess x").ok
        and !update(start, 1, "guess").ok and !update(start, 1, "frobnicate").ok
        and update(start, 1, "guess 9").lives == 3 and update(start, 1, "guess 9").score == 50
        and !update(start, 1, "line a").ok and !update(start, 1, "paste").ok and !update(start, 1, "get ca97").ok
        and !update(start, 1, "example").ok and update(start, 1, "example").game == 1
        and !update(init(0), 1, "guess 1").ok and !update(init(0), 1, "next").ok and !update(start, 1, "next").ok
}
# Quitting unlocks the tool with its snippets intact; forged snapshots fail.
expect {
    back = run(["line a", "paste", "challenge", "quit", "get ca97"])
    back.ok and back.game == 0 and List.len(back.snippets) == 1
        and restore("guess 3") == init(0) and restore("challenge\nhint\nhint") == init(0)
        and restore("challenge\nnext") == init(0) and restore("challenge\nguess 9") == init(0)
        and restore("challenge\nguess 3").round == 2
}

# Second pass: grades S-F are all reachable (win S/A/B/C by faults; loss
# D/E/F by round reached), and shown in the view.
expect {
    perfect = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1"])
    hinted_win = run(["challenge", "hint", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1"])
    scrappy = run(["challenge", "hint", "guess 1", "guess 1", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1"])
    two_faults = run(["challenge", "guess 1", "guess 1", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1"])
    grade(perfect) == "S" and Str.contains(view(perfect), "Grade: S")
        and grade(hinted_win) == "A" and hinted_win.score == 1120
        and grade(two_faults) == "B" and two_faults.game == 2
        and grade(scrappy) == "C" and scrappy.game == 2 and scrappy.score == 1100 and scrappy.lives == 1
}
expect {
    deep = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 2", "guess 2", "guess 2"])
    mid = run(["challenge", "guess 3", "guess 1", "guess 1", "guess 1"])
    early = run(["challenge", "guess 1", "guess 1", "guess 1"])
    deep.game == 3 and grade(deep) == "D" and deep.score == 425
        and grade(mid) == "E" and grade(early) == "F" and Str.contains(view(early), "Grade: F")
}
# Restart/quit/reset rotate the variant: the eliminated/memorised answer
# (option 3 in round 1) is wrong after a restart, option 1 is right.
expect {
    rotated = run(["challenge", "guess 1", "restart", "guess 3", "guess 1"])
    reentered = run(["challenge", "quit", "challenge", "guess 1"])
    reset_run = run(["challenge", "reset", "challenge", "guess 1"])
    rotated.round == 2 and rotated.lives == 2 and rotated.score == 125 and rotated.variant == 1
        and reentered.round == 2 and reentered.variant == 1
        and reset_run.round == 2 and reset_run.variant == 1
        and restore(snapshot(rotated)) == rotated
}
# The init seed shifts the first run (seed 7: round 1 answer is option 2),
# and the snapshot encodes it so restore replays the same questions.
expect {
    seeded = update(update(init(7), 1, "challenge"), 1, "guess 2")
    seeded.round == 2 and seeded.log == ["challenge#7", "guess 2"] and restore(snapshot(seeded)) == seeded
        and !update(init(0), 1, "challenge#7").ok and update(init(0), 1, "challenge#7").game == 0
}
# Legacy plain snapshots replay their original variant; forged variants are
# capped, only on fresh-start entries, and still have to be played. A `#`
# inside snippet text is not an encoding.
expect {
    restore("challenge\nguess 3\nguess 3\nguess 2\nguess 1\nguess 1").score == 1150
        and restore("challenge\nrestart\nguess 3").round == 2
        and restore("challenge#7\nguess 2").round == 2
        and restore("challenge#x") == init(0) and restore("guess#1") == init(0)
        and restore("challenge#1000001") == init(0)
        and List.len(restore("line a#b\npaste").snippets) == 1
}
# Junk and extra arguments are loud ERRORs with zero state change, in the
# game and in the tool; the Buttons row drops hint once it cannot be bought.
expect {
    start = run(["challenge"])
    tool = run(["line a"])
    !update(start, 1, "guess 1 extra").ok and Str.starts_with(update(start, 1, "guess 1 extra").message, "ERROR:")
        and update(start, 1, "hint extra").log == start.log and update(start, 1, "restart extra").score == 50
        and update(start, 1, "bogus").lives == 3 and update(start, 1, "bogus").round == 1
        and !update(init(0), 1, "challenge extra").ok
        and Str.starts_with(update(tool, 1, "list extra").message, "ERROR:") and update(tool, 1, "list extra").draft == ["a"]
        and Str.starts_with(update(tool, 1, "draft x").message, "ERROR:")
        and Str.contains(view(run(["challenge", "hint"])), "Buttons: guess 1 | guess 2 | guess 3 | restart | quit")
}
# Level 2 escalates: hint costs 35 and a wrong guess costs 30 (was 30/25).
expect {
    level2 = run(["challenge", "guess 3", "guess 3", "guess 2", "guess 1", "guess 1", "next"])
    update(level2, 1, "hint").score == 1115 and update(level2, 1, "guess 1").score == 1120
        and update(level2, 1, "guess 1").faults == 1
}
