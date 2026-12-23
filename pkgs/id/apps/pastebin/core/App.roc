import lib.Ui
import lib.Line
import lib.RocJson
import graph.Graph

## pastebin: a content-addressed pastebin (everyday utility suite, #21554).
##
## A paste is named by the SHA-256 of its text, so the same text always
## gets the same id, on every device, and a stored paste can be checked
## against its own name. Titles are labels beside the text and are not
## part of the name. Pasting text that is already stored adds nothing and
## answers with the existing id.
##
## Several participants can share one board. Each has their own draft
## while typing, and only the author of a paste can retitle or delete it.
##
## The app is pure (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface):
## - `paste [title]` starts a paste. Every following line is text until a
##   line holding only `.`, which saves it; `.cancel` throws the draft
##   away. To store a line that is only a dot, type `..` (a leading dot is
##   removed from any line that starts with two).
## - `show <id>`, `raw <id>`: an id is at least 4 leading hex digits of the
##   hash, with or without `sha256:` in front, as long as it is unique
## - `list`, `find <text>`
## - `verify <id>`: hash the stored text again and compare with its name
## - `title <id> <text>`, `delete <id>`: the author's own pastes only

Paste : {
    hash : Str,
    title : Str,
    author : U64,
    text : Str,
    lines : U64,
    bytes : U64,
}

Draft : { pid : U64, title : Str, lines : List(Str), bytes : U64 }

TtlEntry : { hash : Str, secs : U64 }

Model : {
    pastes : List(Paste),
    drafts : List(Draft),
    selected : Str,
    steps : U64,
    last_msg : Str,
    pins : List(Str),
    ttls : List(TtlEntry),
}

max_pastes : U64
max_pastes = 200

max_paste_lines : U64
max_paste_lines = 400

max_paste_bytes : U64
max_paste_bytes = 32768

max_total_bytes : U64
max_total_bytes = 262144

max_title : U64
max_title = 80

min_id : U64
min_id = 4

short_len : U64
short_len = 12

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

init : U64 -> Model
init = |_seed| { pastes: [], drafts: [], selected: "", steps: 0, last_msg: "READY pastebin", pins: [], ttls: [] }

## ---- update ----------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, raw_ev| {
    line = Line.format_line(raw_ev)
    match draft_of(model.drafts, pid) {
        Ok(d) => draft_line(model, pid, d, line)
        Err(_) => command(model, pid, Str.trim(line))
    }
}

command : Model, U64, Str -> Model
command = |model, pid, line| {
    cmd = Line.parse_line(line)
    arg0 = List.get(cmd.args, 0) ?? ""
    arg1 = List.get(cmd.args, 1) ?? ""
    match cmd.command {
        "" => model
        "paste" => start(model, pid, clip_bytes(rest_after(line, 1), max_title))
        "show" => show(model, arg0)
        "raw" => raw(model, arg0)
        "list" => say(model, list_text(model.pastes))
        "find" => find(model, rest_after(line, 1))
        "verify" => verify(model, arg0)
        "title" => retitle(model, pid, arg0, clip_bytes(rest_after(line, 2), max_title))
        "delete" => delete(model, pid, arg0)
        "diff" => diff_pastes(model, arg0, arg1)
        "pin" => pin_paste(model, arg0, Bool.True)
        "unpin" => pin_paste(model, arg0, Bool.False)
        "ttl" => set_ttl(model, pid, arg0, arg1)
        _ => say(model, "ERROR unknown command ${cmd.command}")
    }
}

next_step : U64 -> U64
next_step = |n| if n < 18446744073709551615 { n + 1 } else { n }

say : Model, Str -> Model
say = |model, msg| {
    ..model,
    steps: next_step(model.steps),
    last_msg: msg,
}

with_drafts : Model, List(Draft), Str -> Model
with_drafts = |model, drafts, msg| {
    ..model,
    drafts,
    steps: next_step(model.steps),
    last_msg: msg,
}

with_pastes : Model, List(Paste), List(Draft), Str, Str -> Model
with_pastes = |model, pastes, drafts, selected, msg| {
    ..model,
    pastes,
    drafts,
    selected,
    steps: next_step(model.steps),
    last_msg: msg,
}

start : Model, U64, Str -> Model
start = |model, pid, title| {
    draft = { pid, title, lines: [], bytes: 0 }
    with_drafts(model, List.append(model.drafts, draft), "PASTE type the text; a line with only . saves it, .cancel stops")
}

draft_line : Model, U64, Draft, Str -> Model
draft_line = |model, pid, d, line| {
    others = List.keep_if(model.drafts, |x| x.pid != pid)
    if line == "." {
        commit(model, pid, d, others)
    } else if Str.trim(line) == ".cancel" {
        with_drafts(model, others, "CANCELLED the paste")
    } else {
        text = if starts_with(line, "..") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(line), 1)) } else { line }
        size = List.len(Str.to_utf8(text)) + 1
        if List.len(d.lines) >= max_paste_lines or d.bytes + size > max_paste_bytes + 1 {
            with_drafts(model, others, "ERROR the paste is too long (400 lines or 32768 bytes); nothing saved")
        } else {
            next = { pid, title: d.title, lines: List.append(d.lines, text), bytes: d.bytes + size }
            with_drafts(model, List.append(others, next), "PASTE ${List.len(next.lines).to_str()} lines")
        }
    }
}

commit : Model, U64, Draft, List(Draft) -> Model
commit = |model, pid, d, others| {
    if List.is_empty(d.lines) {
        with_drafts(model, others, "ERROR an empty paste is not saved")
    } else {
        text = Str.join_with(d.lines, "\n")
        hash = sha256_hex(Str.to_utf8(text))
        match by_hash(model.pastes, hash) {
            Ok(p) => with_pastes(model, model.pastes, others, p.hash, "EXISTS ${short(p.hash)} has the same text; nothing new stored")
            Err(_) => {
                bytes = List.len(Str.to_utf8(text))
                if List.len(model.pastes) >= max_pastes {
                    with_drafts(model, others, "ERROR the board is full (200 pastes)")
                } else if total_bytes(model.pastes) + bytes > max_total_bytes {
                    with_drafts(model, others, "ERROR the board is full (256 KiB of text)")
                } else {
                    paste = { hash, title: d.title, author: pid, text, lines: List.len(d.lines), bytes }
                    with_pastes(model, List.append(model.pastes, paste), others, hash, "SAVED ${short(hash)} ${paste.lines.to_str()} lines ${bytes.to_str()} bytes")
                }
            }
        }
    }
}

show : Model, Str -> Model
show = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => with_pastes(model, model.pastes, model.drafts, p.hash, Str.join_with(detail_lines(p), "\n"))
}

detail_lines : Paste -> List(Str)
detail_lines = |p| List.concat(
    [
        "PASTE ${short(p.hash)} ${title_or_untitled(p.title)}",
        "sha256:${p.hash}",
        "${p.lines.to_str()} lines, ${p.bytes.to_str()} bytes, by participant ${p.author.to_str()}",
        "---",
    ],
    Str.split_on(p.text, "\n"),
)

raw : Model, Str -> Model
raw = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => with_pastes(model, model.pastes, model.drafts, p.hash, p.text)
}

list_text : List(Paste) -> Str
list_text = |pastes| {
    if List.is_empty(pastes) {
        "LIST (empty)"
    } else {
        header = "LIST ${List.len(pastes).to_str()} pastes"
        Str.join_with(List.concat([header], List.map(pastes, summary)), "\n")
    }
}

summary : Paste -> Str
summary = |p| "${short(p.hash)} ${p.lines.to_str()}L ${title_or_untitled(p.title)}"

find : Model, Str -> Model
find = |model, text| {
    needle = lower(Str.trim(text))
    if needle == "" {
        say(model, "ERROR usage: find <text>")
    } else {
        hits = List.keep_if(model.pastes, |p| Str.contains(lower(p.title), needle) or Str.contains(lower(p.text), needle))
        if List.is_empty(hits) {
            say(model, "FOUND nothing for ${needle}")
        } else {
            say(model, Str.join_with(List.concat(["FOUND ${List.len(hits).to_str()}"], List.map(hits, summary)), "\n"))
        }
    }
}

verify : Model, Str -> Model
verify = |model, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if sha256_hex(Str.to_utf8(p.text)) == p.hash {
            say(model, "VERIFIED ${short(p.hash)} matches its sha256")
        } else {
            say(model, "MISMATCH ${short(p.hash)} no longer matches its sha256")
        }
    }
}

retitle : Model, U64, Str, Str -> Model
retitle = |model, pid, raw_id, title| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can retitle ${short(p.hash)}")
        } else {
            changed = { hash: p.hash, title, author: p.author, text: p.text, lines: p.lines, bytes: p.bytes }
            pastes = List.map(model.pastes, |x| if x.hash == p.hash { changed } else { x })
            msg = if title == "" { "UNTITLED ${short(p.hash)}" } else { "TITLED ${short(p.hash)} ${title}" }
            with_pastes(model, pastes, model.drafts, p.hash, msg)
        }
    }
}

delete : Model, U64, Str -> Model
delete = |model, pid, raw_id| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can delete ${short(p.hash)}")
        } else {
            selected = if model.selected == p.hash { "" } else { model.selected }
            next = {
                ..model,
                pins: List.keep_if(model.pins, |h| h != p.hash),
                ttls: List.keep_if(model.ttls, |t| t.hash != p.hash),
            }
            with_pastes(next, List.keep_if(model.pastes, |x| x.hash != p.hash), model.drafts, selected, "DELETED ${short(p.hash)}")
        }
    }
}

pin_paste : Model, Str, Bool -> Model
pin_paste = |model, raw_id, should_pin| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if should_pin {
            pins = if List.any(model.pins, |h| h == p.hash) { model.pins } else { List.append(model.pins, p.hash) }
            { ..model, pins, selected: p.hash, steps: next_step(model.steps), last_msg: "PINNED ${short(p.hash)}" }
        } else {
            pins = List.keep_if(model.pins, |h| h != p.hash)
            { ..model, pins, selected: p.hash, steps: next_step(model.steps), last_msg: "UNPINNED ${short(p.hash)}" }
        }
    }
}

set_ttl : Model, U64, Str, Str -> Model
set_ttl = |model, pid, raw_id, secs_str| match resolve(model.pastes, raw_id) {
    Err(msg) => say(model, msg)
    Ok(p) => {
        if p.author != pid {
            say(model, "ERROR only the author can set ttl on ${short(p.hash)}")
        } else {
            match U64.from_str(secs_str) {
                Err(_) => say(model, "ERROR usage: ttl <id> <seconds> (0 clears, max 31536000)")
                Ok(secs) if secs > 31536000 => say(model, "ERROR ttl must be between 0 and 31536000 seconds")
                Ok(0) => {
                    ttls = List.keep_if(model.ttls, |t| t.hash != p.hash)
                    { ..model, ttls, selected: p.hash, steps: next_step(model.steps), last_msg: "TTL cleared for ${short(p.hash)}" }
                }
                Ok(secs) => {
                    others = List.keep_if(model.ttls, |t| t.hash != p.hash)
                    ttls = List.append(others, { hash: p.hash, secs })
                    { ..model, ttls, selected: p.hash, steps: next_step(model.steps), last_msg: "TTL ${short(p.hash)} ${secs.to_str()}s" }
                }
            }
        }
    }
}

diff_pastes : Model, Str, Str -> Model
diff_pastes = |model, raw_a, raw_b| {
    if raw_a == "" or raw_b == "" {
        say(model, "ERROR usage: diff <id1> <id2>")
    } else {
        match resolve(model.pastes, raw_a) {
            Err(msg) => say(model, msg)
            Ok(pa) => match resolve(model.pastes, raw_b) {
                Err(msg) => say(model, msg)
                Ok(pb) => {
                    la = Str.split_on(pa.text, "\n")
                    lb = Str.split_on(pb.text, "\n")
                    res = diff_lines_loop(la, lb, 0, 0, { out: [], same: 0, del: 0, add: 0 })
                    hdr = "DIFF ${short(pa.hash)} ${short(pb.hash)} (${res.same.to_str()} same, -${res.del.to_str()}, +${res.add.to_str()})"
                    say(model, Str.join_with(List.prepend(List.take_first(res.out, 200), hdr), "\n"))
                }
            }
        }
    }
}

diff_lines_loop : List(Str), List(Str), U64, U64, { out : List(Str), same : U64, del : U64, add : U64 } -> { out : List(Str), same : U64, del : U64, add : U64 }
diff_lines_loop = |la, lb, ia, ib, acc| {
    if List.len(acc.out) >= 200 {
        acc
    } else {
        match (List.get(la, ia), List.get(lb, ib)) {
            (Err(_), Err(_)) => acc
            (Ok(a), Err(_)) => diff_lines_loop(la, lb, ia + 1, ib, { ..acc, out: List.append(acc.out, "- ${a}"), del: acc.del + 1 })
            (Err(_), Ok(b)) => diff_lines_loop(la, lb, ia, ib + 1, { ..acc, out: List.append(acc.out, "+ ${b}"), add: acc.add + 1 })
            (Ok(a), Ok(b)) if a == b => diff_lines_loop(la, lb, ia + 1, ib + 1, { ..acc, out: List.append(acc.out, "  ${a}"), same: acc.same + 1 })
            (Ok(a), Ok(b)) => {
                next_a_matches_b = List.get(la, ia + 1) == Ok(b)
                next_b_matches_a = List.get(lb, ib + 1) == Ok(a)
                if next_a_matches_b and !next_b_matches_a {
                    diff_lines_loop(la, lb, ia + 1, ib, { ..acc, out: List.append(acc.out, "- ${a}"), del: acc.del + 1 })
                } else if next_b_matches_a and !next_a_matches_b {
                    diff_lines_loop(la, lb, ia, ib + 1, { ..acc, out: List.append(acc.out, "+ ${b}"), add: acc.add + 1 })
                } else {
                    both = List.append(List.append(acc.out, "- ${a}"), "+ ${b}")
                    diff_lines_loop(la, lb, ia + 1, ib + 1, { ..acc, out: both, del: acc.del + 1, add: acc.add + 1 })
                }
            }
        }
    }
}

## ---- lookup ----------------------------------------------------------------

## A paste by a unique prefix of its hash, `sha256:` optional.
resolve : List(Paste), Str -> Try(Paste, Str)
resolve = |pastes, raw_id| {
    typed = lower(Str.trim(raw_id))
    want = if starts_with(typed, "sha256:") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(typed), 7)) } else { typed }
    n = List.len(Str.to_utf8(want))
    if n < min_id {
        Err("ERROR give at least 4 characters of the paste id")
    } else if !(List.all(Str.to_utf8(want), is_hex)) {
        Err("ERROR a paste id is hex digits")
    } else {
        hits = List.keep_if(pastes, |p| starts_with(p.hash, want))
        count = List.len(hits)
        if count == 0 {
            Err("ERROR no paste ${want}")
        } else if count > 1 {
            Err("ERROR ${want} matches ${count.to_str()} pastes; give more characters")
        } else {
            match List.first(hits) {
                Ok(p) => Ok(p)
                Err(_) => Err("ERROR no paste ${want}")
            }
        }
    }
}

by_hash : List(Paste), Str -> Try(Paste, Str)
by_hash = |pastes, hash| match List.first(List.keep_if(pastes, |p| p.hash == hash)) {
    Ok(p) => Ok(p)
    Err(_) => Err("NONE")
}

draft_of : List(Draft), U64 -> Try(Draft, Str)
draft_of = |drafts, pid| match List.first(List.keep_if(drafts, |d| d.pid == pid)) {
    Ok(d) => Ok(d)
    Err(_) => Err("NONE")
}

total_bytes : List(Paste) -> U64
total_bytes = |pastes| List.fold(pastes, 0, |acc, p| acc + p.bytes)

short : Str -> Str
short = |hash| Str.from_utf8_lossy(List.take_first(Str.to_utf8(hash), short_len))

title_or_untitled : Str -> Str
title_or_untitled = |title| if title == "" { "(untitled)" } else { title }

is_hex : U8 -> Bool
is_hex = |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102)

## ---- text helpers ----------------------------------------------------------

starts_with : Str, Str -> Bool
starts_with = |s, prefix| {
    p = Str.to_utf8(prefix)
    List.take_first(Str.to_utf8(s), List.len(p)) == p
}

lower : Str -> Str
lower = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## At most `n` bytes, never splitting a UTF-8 character.
clip_bytes : Str, U64 -> Str
clip_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= n { s } else { Str.from_utf8_lossy(List.take_first(bytes, char_boundary(bytes, n))) }
}

char_boundary : List(U8), U64 -> U64
char_boundary = |bytes, n| {
    b = List.get(bytes, n) ?? 0
    if n == 0 or b < 128 or b >= 192 { n } else { char_boundary(bytes, n - 1) }
}

scan_until : List(U8), U64, (U8 -> Bool) -> U64
scan_until = |bytes, idx, stop| match List.get(bytes, idx) {
    Ok(b) => if stop(b) { idx } else { scan_until(bytes, idx + 1, stop) }
    Err(_) => idx
}

## The text after the first `n` space-separated words, with its own spacing.
rest_after : Str, U64 -> Str
rest_after = |line, n| Str.trim(Str.from_utf8_lossy(skip_words(Str.to_utf8(Str.trim(line)), 0, n)))

skip_words : List(U8), U64, U64 -> List(U8)
skip_words = |bytes, idx, n| {
    if n == 0 {
        List.drop_first(bytes, idx)
    } else {
        word_end = scan_until(bytes, idx, |b| b == 32)
        after = scan_until(bytes, word_end, |b| b != 32)
        skip_words(bytes, after, n - 1)
    }
}

## ---- SHA-256 (FIPS 180-4) ---------------------------------------------------
## 32-bit words held in U64 and masked after every step.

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

word_at : List(U8), U64, U64 -> U64
word_at = |bytes, base, i| {
    b = |k| (List.get(bytes, base + i * 4 + k) ?? 0).to_u64()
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

## One 64-byte block, read in place at `base` so long texts are not copied.
sha_block : List(U64), List(U8), U64 -> List(U64)
sha_block = |hs, padded, base| {
    w = sha_schedule(List.map(seq(16), |i| word_at(padded, base, i)))
    hv = |k| List.get(hs, k) ?? 0
    start_state = { a: hv(0), b: hv(1), c: hv(2), d: hv(3), e: hv(4), f: hv(5), g: hv(6), h: hv(7) }
    out = sha_round(start_state, w, 0)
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
        sha_blocks(sha_block(hs, padded, offset), padded, offset + 64)
    }
}

hex_digits : List(U8)
hex_digits = Str.to_utf8("0123456789abcdef")

word_hex : U64 -> List(U8)
word_hex = |word| List.map([28, 24, 20, 16, 12, 8, 4, 0], |s| List.get(hex_digits, U64.bitwise_and(U64.shr_zf_wrap(word, s), 15)) ?? 48)

sha256_hex : List(U8) -> Str
sha256_hex = |bytes| {
    hs = sha_blocks(sha_h0, sha_pad(bytes), 0)
    Str.from_utf8_lossy(List.fold(hs, [], |acc, w| List.concat(acc, word_hex(w))))
}

seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

## ---- views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.pastes) {
        [Ui.item_text("(no pastes yet)")]
    } else {
        List.map(model.pastes, |p| Ui.item_text(summary(p)))
    }
    detail = match by_hash(model.pastes, model.selected) {
        Ok(p) => [Ui.card(title_or_untitled(p.title), List.map(List.take_first(detail_lines(p), 64), Ui.text))]
        Err(_) => []
    }
    drafting = List.len(model.drafts)
    root = Ui.document([
        Ui.page("Pastebin", List.concat(
            [
                Ui.heading(1, "Pastebin"),
                Ui.text("Each paste is named by the SHA-256 of its text, so the same text always has the same id."),
                Ui.card("Pastes", [Ui.list("unordered", items)]),
            ],
            List.concat(
                detail,
                [
                    Ui.text(if drafting == 0 { "Nobody is typing a paste." } else { "${drafting.to_str()} paste(s) being typed." }),
                    Ui.text("Status: ${model.last_msg}"),
                ],
            ),
        )),
    ])
    Ui.render_json(
        Ui.doc("Pastebin", root, [
            Ui.action("list", "list", "List pastes"),
            Ui.action("paste", "paste", "Start a paste"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    mode = if is_found_draft(draft_of(model.drafts, 1)) { " typing" } else { "" }
    header = "PASTEBIN ${List.len(model.pastes).to_str()}${mode}"
    Line.format_lines(List.concat([header], Str.split_on(model.last_msg, "\n")))
}

is_found_draft : Try(Draft, Str) -> Bool
is_found_draft = |r| match r {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## ---- records, snapshot, restore ----------------------------------------------

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

persistence_hint : Model -> Str
persistence_hint = |model| if !List.is_empty(model.pins) { "pinned_permanent" } else { "auto_saved" }

graph_proposal_str : Model -> Str
graph_proposal_str = |model| {
    hint = persistence_hint(model)
    any_pinned = !List.is_empty(model.pins)
    base_ops = [
        Document("id.workspace/v1:pastebin:board", snapshot(model)),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", "pastebin"),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", model.steps.to_i64_wrap()),
        BoolProperty("$0", "pinned", any_pinned),
    ]
    paste_ops = List.fold(List.take_first(model.pastes, 16), [], |acc, p| {
        label = "id.blob/v1:pastebin:${p.hash}"
        List.concat(acc, [
            Document(label, p.text),
            Link("$0", "contains_paste", label, title_or_untitled(p.title), Bool.False),
        ])
    })
    match Graph.plan_with_limits(List.concat(base_ops, paste_ops), { operations: 64, bytes: 65536 }) {
        Ok(text) => text
        Err(_) => "{\"operations\":[]}"
    }
}

records : Model -> Str
records = |model| {
    pastes_json = "[${Str.join_with(List.map(model.pastes, |p| "{\"id\":${Line.json_quote("sha256:${p.hash}")},\"title\":${Line.json_quote(p.title)},\"lines\":${p.lines.to_str()},\"bytes\":${p.bytes.to_str()}}"), ",")}]"
    pins_json = "[${Str.join_with(List.map(model.pins, |h| Line.json_quote("sha256:${h}")), ",")}]"
    ttls_json = "[${Str.join_with(List.map(model.ttls, |t| "{\"id\":${Line.json_quote("sha256:${t.hash}")},\"secs\":${t.secs.to_str()}}"), ",")}]"
    presets_json = "[${Str.join_with(List.map(model.pins, |h| "{\"name\":${Line.json_quote(short(h))},\"command\":${Line.json_quote("show ${short(h)}")}}"), ",")}]"
    history_json = "[${Str.join_with(List.map(List.take_first(model.pastes, 16), |p| Line.json_quote("sha256:${p.hash}")), ",")}]"
    any_pinned = !List.is_empty(model.pins)
    ws_export = "{\"schema\":\"id.workspace/v1\",\"app_id\":\"pastebin\",\"rev\":${model.steps.to_str()},\"pinned\":${json_bool_str(any_pinned)},\"preset_count\":${List.len(model.pins).to_str()},\"history_count\":${List.len(model.pastes).to_str()},\"presets\":${presets_json},\"history\":${history_json}}"
    "{\"app_id\":\"pastebin\",\"pastes\":${pastes_json},\"pins\":${pins_json},\"ttls\":${ttls_json},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${ws_export},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    pastes_json = "[${Str.join_with(List.map(model.pastes, |p| "{\"hash\":${Line.json_quote(p.hash)},\"title\":${Line.json_quote(p.title)},\"author\":${p.author.to_str()},\"text\":${Line.json_quote(p.text)}}"), ",")}]"
    drafts_json = "[${Str.join_with(List.map(model.drafts, |d| "{\"pid\":${d.pid.to_str()},\"title\":${Line.json_quote(d.title)},\"lines\":[${Str.join_with(List.map(d.lines, Line.json_quote), ",")}]}"), ",")}]"
    pins_json = "[${Str.join_with(List.map(model.pins, Line.json_quote), ",")}]"
    ttls_json = "[${Str.join_with(List.map(model.ttls, |t| "{\"hash\":${Line.json_quote(t.hash)},\"secs\":${t.secs.to_str()}}"), ",")}]"
    "{\"schema\":\"id.workspace/v1\",\"steps\":${model.steps.to_str()},\"selected\":${Line.json_quote(model.selected)},\"pastes\":${pastes_json},\"drafts\":${drafts_json},\"pins\":${pins_json},\"ttls\":${ttls_json}}"
}

## Restore hashes every paste again and keeps only those whose text still
## matches their name, within the same limits as a fresh paste, so a
## damaged or edited snapshot cannot bring in a paste under a false id.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        pastes = List.fold(array_field(doc, "pastes"), [], |acc, v| {
            body = clean_text(raw_str_field(v, "text"))
            hash = lower(raw_str_field(v, "hash"))
            bytes = List.len(Str.to_utf8(body))
            lines = List.len(Str.split_on(body, "\n"))
            ok = body != ""
            and bytes <= max_paste_bytes
            and lines <= max_paste_lines
            and List.len(acc) < max_pastes
            and total_bytes(acc) + bytes <= max_total_bytes
            and !(is_found_paste(by_hash(acc, hash)))
            and sha256_hex(Str.to_utf8(body)) == hash
            if ok {
                List.append(acc, { hash, title: clip_bytes(str_field(v, "title"), max_title), author: num_field(v, "author"), text: body, lines, bytes })
            } else {
                acc
            }
        })
        drafts = List.fold(array_field(doc, "drafts"), [], |acc, v| {
            pid = num_field(v, "pid")
            lines = List.take_first(List.map(array_field(v, "lines"), |l| match RocJson.as_string(l) {
                Ok(t) => Line.format_line(t)
                Err(_) => ""
            }), max_paste_lines)
            size = List.fold(lines, 0, |n, l| n + List.len(Str.to_utf8(l)) + 1)
            if is_found_draft(draft_of(acc, pid)) or size > max_paste_bytes + 1 {
                acc
            } else {
                List.append(acc, { pid, title: clip_bytes(str_field(v, "title"), max_title), lines, bytes: size })
            }
        })
        pins = List.fold(array_field(doc, "pins"), [], |acc, v| match RocJson.as_string(v) {
            Ok(raw_h) => {
                h = lower(raw_h)
                if is_found_paste(by_hash(pastes, h)) and !List.any(acc, |x| x == h) { List.append(acc, h) } else { acc }
            }
            Err(_) => acc
        })
        ttls = List.fold(array_field(doc, "ttls"), [], |acc, v| {
            h = lower(raw_str_field(v, "hash"))
            s = num_field(v, "secs")
            if s >= 1 and s <= 31536000 and is_found_paste(by_hash(pastes, h)) and !List.any(acc, |x| x.hash == h) {
                List.append(acc, { hash: h, secs: s })
            } else {
                acc
            }
        })
        selected = raw_str_field(doc, "selected")
        {
            pastes,
            drafts,
            selected: if is_found_paste(by_hash(pastes, selected)) { selected } else { "" },
            steps: num_field(doc, "steps"),
            last_msg: "RESTORED ${List.len(pastes).to_str()} pastes",
            pins,
            ttls,
        }
    }
}

is_found_paste : Try(Paste, Str) -> Bool
is_found_paste = |r| match r {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

## Paste text keeps its line breaks; each line is made escape-free.
clean_text : Str -> Str
clean_text = |t| Str.join_with(List.map(Str.split_on(t, "\n"), Line.format_line), "\n")

array_field : RocJson, Str -> List(RocJson)
array_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

raw_str_field : RocJson, Str -> Str
raw_str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(t) => t
        Err(_) => ""
    }
    Err(_) => ""
}

str_field : RocJson, Str -> Str
str_field = |doc, key| Line.format_line(raw_str_field(doc, key))

num_field : RocJson, Str -> U64
num_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(t) => match U64.from_str(t) {
            Ok(n) if n <= 999999999999999999 => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

## ---- tests -------------------------------------------------------------------

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

msg_of : List(Str) -> Str
msg_of = |lines| run(lines).last_msg

## FIPS 180-2 vectors, including the empty message and a two-block message.
expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect sha256_hex([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect sha256_hex(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"

## "hello\nworld" hashes as one text with a single line break.
hello_hash : Str
hello_hash = sha256_hex(Str.to_utf8("hello\nworld"))

expect msg_of(["paste greeting", "hello", "world", "."]) == "SAVED ${short(hello_hash)} 2 lines 11 bytes"
expect msg_of(["paste", "hello", "world", ".", "paste again", "hello", "world", "."]) == "EXISTS ${short(hello_hash)} has the same text; nothing new stored"
expect List.len(run(["paste", "hello", "world", ".", "paste again", "hello", "world", "."]).pastes) == 1
expect msg_of(["paste", "."]) == "ERROR an empty paste is not saved"
expect msg_of(["paste", "hello", ".cancel"]) == "CANCELLED the paste"
expect run(["paste", "hello", ".cancel"]).pastes == []
expect msg_of(["paste", "a", "b"]) == "PASTE 2 lines"
expect Str.contains(stdio_view(run(["paste", "a"])), "PASTEBIN 0 typing")

## A doubled leading dot stores a lone dot; leading spaces are kept.
expect {
    m = run(["paste code", "fn main() {", "    ok", "..", "}", "."])
    p = List.first(m.pastes) ?? { hash: "", title: "", author: 0, text: "", lines: 0, bytes: 0 }
    p.text == "fn main() {\n    ok\n.\n}" and p.title == "code" and p.lines == 4
}

expect Str.contains(msg_of(["paste greeting", "hello", "world", ".", "show ${Str.from_utf8_lossy(List.take_first(Str.to_utf8(hello_hash), 6))}"]), "sha256:${hello_hash}")
expect msg_of(["paste", "hello", "world", ".", "raw sha256:${short(hello_hash)}"]) == "hello\nworld"
expect msg_of(["paste", "hello", "world", ".", "show ab"]) == "ERROR give at least 4 characters of the paste id"
expect msg_of(["paste", "hello", "world", ".", "show zzzz"]) == "ERROR a paste id is hex digits"
expect msg_of(["show 0000"]) == "ERROR no paste 0000"
expect msg_of(["paste", "hello", "world", ".", "verify ${short(hello_hash)}"]) == "VERIFIED ${short(hello_hash)} matches its sha256"
expect msg_of(["paste notes", "hello", "world", ".", "find WORLD"]) == "FOUND 1\n${short(hello_hash)} 2L notes"
expect msg_of(["paste", "hello", ".", "find zebra"]) == "FOUND nothing for zebra"
expect msg_of(["list"]) == "LIST (empty)"
expect msg_of(["paste", "hello", "world", ".", "list"]) == "LIST 1 pastes\n${short(hello_hash)} 2L (untitled)"
expect msg_of(["paste", "hello", "world", ".", "title ${short(hello_hash)} greeting", "list"]) == "LIST 1 pastes\n${short(hello_hash)} 2L greeting"
expect msg_of(["paste", "hello", "world", ".", "delete ${short(hello_hash)}", "list"]) == "LIST (empty)"
expect msg_of(["frob"]) == "ERROR unknown command frob"

## Only the author may retitle or delete; drafts are per participant.
expect {
    m1 = update(init(0), 1, "paste mine")
    m2 = update(m1, 2, "paste theirs")
    m3 = update(m2, 1, "hello")
    m4 = update(m3, 2, "other")
    m5 = update(m4, 1, "world")
    m6 = update(update(m5, 1, "."), 2, ".")
    m7 = update(m6, 2, "delete ${short(hello_hash)}")
    List.len(m6.pastes) == 2 and m7.last_msg == "ERROR only the author can delete ${short(hello_hash)}" and List.len(m7.pastes) == 2
}

## A paste over the size limit is refused whole.
expect {
    long_line = Str.from_utf8_lossy(List.repeat(120, 1000))
    lines = List.concat(["paste big"], List.repeat(long_line, 33))
    m = run(lines)
    m.last_msg == "ERROR the paste is too long (400 lines or 32768 bytes); nothing saved" and m.drafts == [] and m.pastes == []
}

expect {
    m = run(["paste greeting", "hello", "world", ".", "paste", "  indented", "..", ".", "paste half", "typing"])
    r = restore(snapshot(m))
    r.pastes == m.pastes and r.drafts == m.drafts and r.selected == m.selected and r.steps == m.steps
}

## A snapshot whose text was edited no longer matches its name and is dropped.
expect {
    snap = snapshot(run(["paste", "hello", "world", "."]))
    edited = Str.join_with(Str.split_on(snap, "hello"), "HELLO")
    restore(edited).pastes == []
}
expect restore("{{nope").pastes == []
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect Str.contains(view(run(["paste", "hello", "world", "."])), "sha256:${hello_hash}")
expect !Line.has_escape(stdio_view(run(["paste", "red \u(001b)[31mtext", ".", "raw ${short(sha256_hex(Str.to_utf8("red text")))}"])))
expect Str.contains(records(run(["paste", "hello", "world", "."])), "\"id\":\"sha256:${hello_hash}\"")

## M4 Hardened Oracles: diff, pin/unpin, ttl, id.workspace/v1 + Graph.plan.
expect {
    h2 = sha256_hex(Str.to_utf8("hello\nroc"))
    m = run(["paste a", "hello", "world", ".", "paste b", "hello", "roc", ".", "diff ${short(hello_hash)} ${short(h2)}"])
    Str.contains(m.last_msg, "- world") and Str.contains(m.last_msg, "+ roc") and Str.contains(m.last_msg, "  hello")
}

expect {
    m0 = run(["paste a", "hello", "world", "."])
    m1 = update(m0, 1, "pin ${short(hello_hash)}")
    m2 = update(m1, 1, "ttl ${short(hello_hash)} 3600")
    r = restore(snapshot(m2))
    rec0 = records(m0)
    rec2 = records(m2)
    m1.last_msg == "PINNED ${short(hello_hash)}"
    and m2.last_msg == "TTL ${short(hello_hash)} 3600s"
    and r.pins == m2.pins
    and r.ttls == m2.ttls
    and Str.contains(rec0, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(rec2, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec2, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec2, "id.blob/v1:pastebin:")
}

## Regression (M7): non-author ttl is rejected and author delete clears pins and ttls.
expect {
    m0 = run(["paste a", "hello", "world", "."])
    other = update(m0, 2, "ttl ${short(hello_hash)} 60")
    m1 = update(update(m0, 1, "pin ${short(hello_hash)}"), 1, "ttl ${short(hello_hash)} 60")
    deleted = update(m1, 1, "delete ${short(hello_hash)}")
    Str.starts_with(other.last_msg, "ERROR only the author")
    and other.ttls == []
    and deleted.pastes == []
    and deleted.pins == []
    and deleted.ttls == []
}

## Regression (F5): U64::MAX steps snapshot restores cleanly and list does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"steps\":18446744073709551615,\"selected\":\"\",\"pastes\":[],\"drafts\":[],\"pins\":[],\"ttls\":[]}")
    after = update(m, 1, "list")
    after.last_msg == "LIST (empty)"
}
