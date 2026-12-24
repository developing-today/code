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

## `bytes` holds the 16 bytes of the identifier, most significant first.
## `kind` is "uuid" or "ulid".
Ident : { kind : Str, bytes : List(U64) }
Parsed : { ok : Bool, id : Ident }

## `mode` is the last result shown: "", "inspect", "compare" or "sort".
Model : { mode : Str, ids : List(Ident), saved : List(Ident), message : Str, ok : Bool }

title = "UUID & ULID Inspector"
app_id = "uuid-ulid-inspect"
help = "Enter inspect followed by a UUID or ULID, compare with two identifiers, or sort with 2 to 8. save keeps the inspected identifier and forget clears the list. Try inspect 01AN4Z07BY79KA1307SR9X4MV3"

max_saved : U64
max_saved = 8

max_sort : U64
max_sort = 8

init : U64 -> Model
init = |_seed| { mode: "", ids: [], saved: [], message: help, ok: Bool.True }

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

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 400) {
    TooLong => fail(model, "Use at most 400 UTF-8 bytes. Enter help for the commands.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply(model, ["inspect", "01AN4Z07BY79KA1307SR9X4MV3"])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, text| { ..model, ok: Bool.False, message: text }

## The first word that does not parse, or "" when all do.
first_bad : List(Str) -> Str
first_bad = |words| List.fold_until(words, "", |found, w| if parse_id(w).ok { Continue(found) } else { Break(w) })

apply : Model, List(Str) -> Model
apply = |model, words| {
    verb = lower_text(Commands.arg(words, 0))
    rest = List.drop_first(words, 1)
    count = List.len(rest)
    bad = first_bad(rest)
    if verb == "inspect" or verb == "compare" or verb == "sort" {
        wanted =
            if verb == "inspect" { count == 1 }
            else if verb == "compare" { count == 2 }
            else { count >= 2 and count <= max_sort }
        if !wanted { fail(model, usage(verb)) }
        else if bad != "" { fail(model, bad_id(bad)) }
        else {
            ids = List.map(rest, |w| parse_id(w).id)
            note =
                if verb == "inspect" { "Times are UTC. Version and variant come from the bits, not from how the identifier was made." }
                else if verb == "compare" { "Identifiers compare as 128-bit numbers, the order of their bytes. ULID text sorts the same way." }
                else { "Sorted as 128-bit numbers, smallest first. Equal identifiers keep their order." }
            { ..model, mode: verb, ids, ok: Bool.True, message: note }
        }
    } else if verb == "save" and count == 0 {
        when_saving(model)
    } else if verb == "forget" and count == 0 {
        { ..model, saved: [], ok: Bool.True, message: "Cleared the saved identifiers." }
    } else {
        fail(model, "Unknown command. ${help}")
    }
}

when_saving : Model -> Model
when_saving = |model| match List.first(model.ids) {
    Ok(id) =>
        if model.mode != "inspect" { fail(model, "Inspect an identifier first, then save it.") }
        else if List.any(model.saved, |s| s == id) { fail(model, "That identifier is already saved.") }
        else if List.len(model.saved) >= max_saved { fail(model, "Up to 8 identifiers can be saved. Enter forget to clear them.") }
        else { { ..model, saved: List.append(model.saved, id), ok: Bool.True, message: "Saved ${canonical(id)}." } }
    Err(_) => fail(model, "Inspect an identifier first, then save it.")
}

usage : Str -> Str
usage = |verb|
    if verb == "inspect" { "Enter inspect and one UUID or ULID." }
    else if verb == "compare" { "Enter compare and two identifiers." }
    else { "Enter sort and 2 to 8 identifiers." }

bad_id : Str -> Str
bad_id = |word| "${word} is not a UUID or ULID. A UUID has 32 hex digits, usually as 8-4-4-4-12; a ULID has 26 Crockford base-32 characters and starts with 0 to 7."

## Parsing. Hex digits, ULID letters and the urn:uuid: prefix ignore case.
lower : List(U8) -> List(U8)
lower = |bytes| List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })

lower_text : Str -> Str
lower_text = |text| Str.from_utf8_lossy(lower(Str.to_utf8(text)))

hex_digit : U8 -> U64
hex_digit = |c|
    if c >= 48 and c <= 57 { U8.to_u64(c) - 48 }
    else if c >= 97 and c <= 102 { U8.to_u64(c) - 87 }
    else { 99 }

## Crockford base 32 without I, L, O and U.
alphabet : List(U8)
alphabet = Str.to_utf8("0123456789abcdefghjkmnpqrstvwxyz")

base32_digit : U8 -> U64
base32_digit = |c| List.fold_until(alphabet, { i: 0, found: 99 }, |acc, a| if a == c { Break({ i: acc.i, found: acc.i }) } else { Continue({ i: acc.i + 1, found: 99 }) }).found

nothing : Parsed
nothing = { ok: Bool.False, id: { kind: "", bytes: [] } }

parse_id : Str -> Parsed
parse_id = |word| {
    raw = lower(Str.to_utf8(word))
    n = List.len(raw)
    if n == 26 { parse_ulid(raw) }
    else if n > 45 { nothing }
    else { parse_uuid(raw) }
}

drop_urn : List(U8) -> List(U8)
drop_urn = |raw| {
    urn = Str.to_utf8("urn:uuid:")
    if List.take_first(raw, 9) == urn { List.drop_first(raw, 9) } else { raw }
}

drop_braces : List(U8) -> List(U8)
drop_braces = |raw| {
    n = List.len(raw)
    if n == 38 and List.first(raw) == Ok(123) and List.last(raw) == Ok(125) { List.sublist(raw, { start: 1, len: 36 }) } else { raw }
}

parse_uuid : List(U8) -> Parsed
parse_uuid = |raw| {
    text = drop_braces(drop_urn(raw))
    dashed = List.len(text) == 36 and List.all([8, 13, 18, 23], |i| List.get(text, i) == Ok(45))
    digits =
        if dashed { List.keep_if(text, |c| c != 45) }
        else if List.len(text) == 32 { text }
        else { [] }
    values = List.map(digits, hex_digit)
    if List.len(values) != 32 or List.any(values, |v| v > 15) { nothing }
    else {
        bytes = List.map(sixteen, |i| nibble(values, 2 * i) * 16 + nibble(values, 2 * i + 1))
        { ok: Bool.True, id: { kind: "uuid", bytes } }
    }
}

sixteen : List(U64)
sixteen = List.map_with_index(List.repeat(0, 16), |_z, i| i)

nibble : List(U64), U64 -> U64
nibble = |values, i| List.get(values, i) ?? 0

## 26 digits of 5 bits make 130 bits, so the first digit must be 0 to 7.
parse_ulid : List(U8) -> Parsed
parse_ulid = |raw| {
    digits = List.map(raw, base32_digit)
    if List.any(digits, |d| d > 31) or (List.first(digits) ?? 99) > 7 { nothing }
    else {
        bytes = List.fold(digits, List.repeat(0, 16), |acc, d| times_add(acc, 32, d))
        { ok: Bool.True, id: { kind: "ulid", bytes } }
    }
}

## Big-endian bytes times `factor` plus `extra`, dropping any carry out.
times_add : List(U64), U64, U64 -> List(U64)
times_add = |bytes, factor, extra| {
    backwards = List.fold(bytes, [], |acc, b| List.prepend(acc, b))
    walked = List.fold(backwards, { out: [], carry: extra }, |acc, b| {
        v = b * factor + acc.carry
        { out: List.prepend(acc.out, v % 256), carry: v / 256 }
    })
    walked.out
}

## Big-endian bytes divided by `divisor`, with the remainder.
Division : { quotient : List(U64), rem : U64 }
divide : List(U64), U64 -> Division
divide = |bytes, divisor| {
    walked = List.fold(bytes, { out: [], rem: 0 }, |acc, b| {
        v = acc.rem * 256 + b
        { out: List.append(acc.out, v / divisor), rem: v % divisor }
    })
    { quotient: walked.out, rem: walked.rem }
}

ulid_text : List(U64) -> Str
ulid_text = |bytes| {
    upper = Str.to_utf8("0123456789ABCDEFGHJKMNPQRSTVWXYZ")
    walked = List.fold(List.repeat(0, 26), { value: bytes, chars: [] }, |acc, _z| {
        step = divide(acc.value, 32)
        { value: step.quotient, chars: List.prepend(acc.chars, List.get(upper, step.rem) ?? 48) }
    })
    Str.from_utf8_lossy(walked.chars)
}

hex_pair : U64 -> Str
hex_pair = |n| {
    chars = Str.to_utf8("0123456789abcdef")
    Str.from_utf8_lossy([List.get(chars, n / 16) ?? 48, List.get(chars, n % 16) ?? 48])
}

hex_span : List(U64), U64, U64 -> Str
hex_span = |bytes, start, len| Str.join_with(List.map(List.sublist(bytes, { start, len }), hex_pair), "")

uuid_text : List(U64) -> Str
uuid_text = |bytes| "${hex_span(bytes, 0, 4)}-${hex_span(bytes, 4, 2)}-${hex_span(bytes, 6, 2)}-${hex_span(bytes, 8, 2)}-${hex_span(bytes, 10, 6)}"

canonical : Ident -> Str
canonical = |id| if id.kind == "ulid" { ulid_text(id.bytes) } else { uuid_text(id.bytes) }

byte : List(U64), U64 -> U64
byte = |bytes, i| List.get(bytes, i) ?? 0

## The big-endian number in bytes `start` to `start + len - 1`.
field : List(U64), U64, U64 -> U64
field = |bytes, start, len| List.fold(List.sublist(bytes, { start, len }), 0, |acc, b| acc * 256 + b)

## Variants: 0xx NCS, 10x RFC, 110 Microsoft, 111 future.
variant : List(U64) -> Str
variant = |bytes| {
    v = byte(bytes, 8)
    if v < 128 { "NCS, reserved" }
    else if v < 192 { "RFC 4122 (RFC 9562)" }
    else if v < 224 { "Microsoft, reserved" }
    else { "reserved for the future" }
}

rfc : List(U64) -> Bool
rfc = |bytes| byte(bytes, 8) >= 128 and byte(bytes, 8) < 192

version : List(U64) -> U64
version = |bytes| byte(bytes, 6) / 16

version_name : U64 -> Str
version_name = |v| match List.get(["", "Gregorian time", "DCE security", "name-based, MD5", "random", "name-based, SHA-1", "reordered Gregorian time", "Unix time, ordered", "custom"], v) {
    Ok(text) => text
    Err(_) => "not assigned"
}

## Gregorian timestamps count 100 ns ticks from 1582-10-15, which is
## 141427 days before 1970-01-01.
gregorian_offset : U64
gregorian_offset = 122192928000000000

ticks_per_ms : U64
ticks_per_ms = 10000

## Ticks since 1582-10-15 for UUIDs and ULIDs that carry a time.
Moment : { known : Bool, ticks : U64, ms_only : Bool }

no_moment : Moment
no_moment = { known: Bool.False, ticks: 0, ms_only: Bool.False }

moment : Ident -> Moment
moment = |id|
    if id.kind == "ulid" { { known: Bool.True, ticks: field(id.bytes, 0, 6) * ticks_per_ms + gregorian_offset, ms_only: Bool.True } }
    else if !rfc(id.bytes) { no_moment }
    else {
        v = version(id.bytes)
        low12 = field(id.bytes, 6, 2) % 4096
        if v == 1 { { known: Bool.True, ticks: low12 * 281474976710656 + field(id.bytes, 4, 2) * 4294967296 + field(id.bytes, 0, 4), ms_only: Bool.False } }
        else if v == 6 { { known: Bool.True, ticks: field(id.bytes, 0, 4) * 268435456 + field(id.bytes, 4, 2) * 4096 + low12, ms_only: Bool.False } }
        else if v == 7 { { known: Bool.True, ticks: field(id.bytes, 0, 6) * ticks_per_ms + gregorian_offset, ms_only: Bool.True } }
        else { no_moment }
    }

pad : U64, U64 -> Str
pad = |n, width| {
    text = n.to_str()
    short = Str.count_utf8_bytes(text)
    if short >= width { text } else { Str.concat(Str.from_utf8_lossy(List.repeat(48, width - short)), text) }
}

## Hinnant's civil_from_days, counting days from 0000-03-01.
civil : U64 -> Str
civil = |days| {
    era = days / 146097
    doe = days - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    bump = if m <= 2 { 1 } else { 0 }
    y = yoe + era * 400 + bump
    "${pad(y, 4)}-${pad(m, 2)}-${pad(d, 2)}"
}

ticks_per_day : U64
ticks_per_day = 864000000000

## 1582-10-15 is day 578041 after 0000-03-01.
time_text : Moment -> Str
time_text = |t| {
    days = t.ticks / ticks_per_day + 578041
    rest = t.ticks % ticks_per_day
    secs = rest / 10000000
    frac = rest % 10000000
    fraction = if t.ms_only { pad(frac / 10000, 3) } else { pad(frac, 7) }
    "${civil(days)}T${pad(secs / 3600, 2)}:${pad(secs / 60 % 60, 2)}:${pad(secs % 60, 2)}.${fraction}Z"
}

grouped : U64 -> Str
grouped = |n| if n < 1000 { n.to_str() } else { "${grouped(n / 1000)},${pad(n % 1000, 3)}" }

node_text : List(U64) -> Str
node_text = |bytes| Str.join_with(List.map(List.sublist(bytes, { start: 10, len: 6 }), hex_pair), ":")

uuid_lines : List(U64) -> List(Str)
uuid_lines = |bytes| {
    head = "UUID ${uuid_text(bytes)}"
    convert = "As ULID: ${ulid_text(bytes)}"
    v = version(bytes)
    t = moment({ kind: "uuid", bytes })
    if List.all(bytes, |b| b == 0) { [head, "The nil UUID: every bit is 0", convert] }
    else if List.all(bytes, |b| b == 255) { [head, "The max UUID: every bit is 1", convert] }
    else if !rfc(bytes) { [head, "Variant: ${variant(bytes)}", "Version: not defined for this variant", convert] }
    else {
        base = [head, "Version ${v.to_str()}: ${version_name(v)}", "Variant: ${variant(bytes)}"]
        timed =
            if v == 1 or v == 6 {
                [
                    "Time: ${time_text(t)}",
                    "Clock sequence: ${(field(bytes, 8, 2) % 16384).to_str()}",
                    "Node: ${node_text(bytes)}",
                ]
            } else if v == 7 {
                ["Time: ${time_text(t)}", "Unix milliseconds: ${grouped(field(bytes, 0, 6))}"]
            } else { [] }
        List.append(List.concat(base, timed), convert)
    }
}

ulid_lines : List(U64) -> List(Str)
ulid_lines = |bytes| {
    t = moment({ kind: "ulid", bytes })
    [
        "ULID ${ulid_text(bytes)}",
        "Time: ${time_text(t)}",
        "Unix milliseconds: ${grouped(field(bytes, 0, 6))}",
        "Randomness: ${hex_span(bytes, 6, 10)}",
        "As UUID: ${uuid_text(bytes)}",
    ]
}

inspect_lines : Ident -> List(Str)
inspect_lines = |id| if id.kind == "ulid" { ulid_lines(id.bytes) } else { uuid_lines(id.bytes) }

## Lexicographic order of equal-length byte lists.
undecided : U64
undecided = 0

less : List(U64), List(U64) -> Bool
less = |a, b| {
    step = List.fold_until(sixteen, undecided, |state, i| {
        x = byte(a, i)
        y = byte(b, i)
        if x < y { Break(1) } else if x > y { Break(2) } else { Continue(state) }
    })
    step == 1
}

label : Ident -> Str
label = |id|
    if id.kind == "ulid" { "ULID" }
    else if List.all(id.bytes, |b| b == 0) { "nil UUID" }
    else if List.all(id.bytes, |b| b == 255) { "max UUID" }
    else if rfc(id.bytes) { "UUID v${version(id.bytes).to_str()}" }
    else { "UUID" }

seconds_text : U64, Bool -> Str
seconds_text = |ticks, ms_only|
    if ms_only { "${grouped(ticks / 10000000)}.${pad(ticks % 10000000 / 10000, 3)} s" }
    else { "${grouped(ticks / 10000000)}.${pad(ticks % 10000000, 7)} s" }

compare_lines : Ident, Ident -> List(Str)
compare_lines = |a, b| {
    order =
        if a.bytes == b.bytes { "Order: the same 128-bit value" }
        else if less(a.bytes, b.bytes) { "Order: the first sorts before the second" }
        else { "Order: the first sorts after the second" }
    ta = moment(a)
    tb = moment(b)
    both = ta.ms_only and tb.ms_only
    gap =
        if !ta.known or !tb.known { [] }
        else if ta.ticks == tb.ticks { ["Time: both at ${time_text(ta)}"] }
        else if ta.ticks < tb.ticks { ["Time: the second is ${seconds_text(tb.ticks - ta.ticks, both)} later"] }
        else { ["Time: the second is ${seconds_text(ta.ticks - tb.ticks, both)} earlier"] }
    List.concat(["First: ${canonical(a)} (${label(a)})", "Second: ${canonical(b)} (${label(b)})", order], gap)
}

## Insertion sort, stable for equal values.
insert : List(Ident), Ident -> List(Ident)
insert = |sorted, id| {
    keep = List.fold_until(sorted, 0, |n, s| if less(id.bytes, s.bytes) { Break(n) } else { Continue(n + 1) })
    List.concat(List.append(List.take_first(sorted, keep), id), List.drop_first(sorted, keep))
}

sort_lines : List(Ident) -> List(Str)
sort_lines = |ids| {
    sorted = List.fold(ids, [], insert)
    List.prepend(List.map_with_index(sorted, |id, i| "${(i + 1).to_str()}. ${canonical(id)} (${label(id)})"), "Sorted ${List.len(ids).to_str()} identifiers:")
}

saved_lines : Model -> List(Str)
saved_lines = |model|
    if List.is_empty(model.saved) { [] }
    else { List.prepend(List.map_with_index(model.saved, |id, i| "${(i + 1).to_str()}. ${canonical(id)} (${label(id)})"), "Saved identifiers:") }

lines : Model -> List(Str)
lines = |model| {
    count = List.len(model.ids)
    first = List.get(model.ids, 0) ?? { kind: "", bytes: [] }
    second = List.get(model.ids, 1) ?? { kind: "", bytes: [] }
    result =
        if model.mode == "inspect" and count == 1 { inspect_lines(first) }
        else if model.mode == "compare" and count == 2 { compare_lines(first, second) }
        else if model.mode == "sort" { sort_lines(model.ids) }
        else { [] }
    List.concat(result, saved_lines(model))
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

## The commands that rebuild the state, joined by semicolons.
snapshot_body : Model -> Str
snapshot_body = |m| {
    kept = List.map(m.saved, |id| "inspect ${canonical(id)};save")
    current = if m.mode == "" { [] } else { ["${m.mode} ${Str.join_with(List.map(m.ids, canonical), " ")}"] }
    Str.join_with(List.concat(kept, current), ";")
}

restore_body : Str -> Model
restore_body = |text| {
    steps = Str.split_on(text, ";")
    if text == "" or Str.count_utf8_bytes(text) > 1200 or List.len(steps) > 2 * max_saved + 1 { init(0) }
    else {
        rebuilt = List.fold(steps, init(0), |m, step| update(m, 1, step))
        if rebuilt.ok and snapshot_body(rebuilt) == text { rebuilt } else { init(0) }
    }
}

# The ULID spec's example, the RFC 9562 test vectors and their conversions.
expect lines(update(init(0), 1, "example")) == ["ULID 01AN4Z07BY79KA1307SR9X4MV3", "Time: 2016-06-13T13:25:20.894Z", "Unix milliseconds: 1,465,824,320,894", "Randomness: 3a66a08c07ce13d25363", "As UUID: 015549f0-1d7e-3a66-a08c-07ce13d25363"]
expect lines(update(init(0), 1, "inspect C232AB00-9414-11EC-B3C8-9F6BDECED846")) == ["UUID c232ab00-9414-11ec-b3c8-9f6bdeced846", "Version 1: Gregorian time", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.0000000Z", "Clock sequence: 13256", "Node: 9f:6b:de:ce:d8:46", "As ULID: 626ANG150M27PB7J4ZDFFCXP26"]
expect lines(update(init(0), 1, "inspect 1EC9414C-232A-6B00-B3C8-9F6BDECED846")) == ["UUID 1ec9414c-232a-6b00-b3c8-9f6bdeced846", "Version 6: reordered Gregorian time", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.0000000Z", "Clock sequence: 13256", "Node: 9f:6b:de:ce:d8:46", "As ULID: 0YS50MR8SADC0B7J4ZDFFCXP26"]
expect lines(update(init(0), 1, "inspect 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["UUID 017f22e2-79b0-7cc3-98c4-dc0c0c07398f", "Version 7: Unix time, ordered", "Variant: RFC 4122 (RFC 9562)", "Time: 2022-02-22T19:22:22.000Z", "Unix milliseconds: 1,645,557,742,000", "As ULID: 01FWHE4YDGFK1SHH6W1G60EECF"]
expect lines(update(init(0), 1, "inspect 919108f7-52d1-4320-9bac-f847db4148a8")) == ["UUID 919108f7-52d1-4320-9bac-f847db4148a8", "Version 4: random", "Variant: RFC 4122 (RFC 9562)", "As ULID: 4HJ44FEMPH8CG9QB7R8ZDM2J58"]
expect lines(update(init(0), 1, "inspect 00000000-0000-0000-0000-000000000000")) == ["UUID 00000000-0000-0000-0000-000000000000", "The nil UUID: every bit is 0", "As ULID: 00000000000000000000000000"]
expect List.get(lines(update(init(0), 1, "inspect FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF")), 1) == Ok("The max UUID: every bit is 1")
expect lines(update(init(0), 1, "inspect 00000000000000000000000000")) == ["ULID 00000000000000000000000000", "Time: 1970-01-01T00:00:00.000Z", "Unix milliseconds: 0", "Randomness: 00000000000000000000", "As UUID: 00000000-0000-0000-0000-000000000000"]
expect List.get(lines(update(init(0), 1, "inspect 7ZZZZZZZZZZZZZZZZZZZZZZZZZ")), 1) == Ok("Time: 10889-08-02T05:31:50.655Z")
expect List.get(lines(update(init(0), 1, "inspect 12345678-1234-1234-1234-123456789abc")), 1) == Ok("Variant: NCS, reserved")
# Every accepted spelling gives the same identifier.
expect {
    spellings = ["919108f752d143209bacf847db4148a8", "{919108F7-52D1-4320-9BAC-F847DB4148A8}", "urn:uuid:919108f7-52d1-4320-9bac-f847db4148a8", "URN:UUID:919108F7-52D1-4320-9BAC-F847DB4148A8"]
    List.all(spellings, |w| List.first(lines(update(init(0), 1, "inspect ${w}"))) == Ok("UUID 919108f7-52d1-4320-9bac-f847db4148a8"))
}
expect List.first(lines(update(init(0), 1, "inspect 01an4z07by79ka1307sr9x4mv3"))) == Ok("ULID 01AN4Z07BY79KA1307SR9X4MV3")
# Round trips between the two forms.
expect {
    words = ["01AN4Z07BY79KA1307SR9X4MV3", "7ZZZZZZZZZZZZZZZZZZZZZZZZZ", "01FWHE4YDGFK1SHH6W1G60EECF", "0000000000000000000000000Z"]
    List.all(words, |w| {
        id = parse_id(w).id
        again = parse_id(uuid_text(id.bytes)).id
        ulid_text(again.bytes) == w
    })
}
# Comparing and sorting.
expect lines(update(init(0), 1, "compare C232AB00-9414-11EC-B3C8-9F6BDECED846 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["First: c232ab00-9414-11ec-b3c8-9f6bdeced846 (UUID v1)", "Second: 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "Order: the first sorts after the second", "Time: both at 2022-02-22T19:22:22.0000000Z"]
expect lines(update(init(0), 1, "compare 01AN4Z07BY79KA1307SR9X4MV3 017F22E2-79B0-7CC3-98C4-DC0C0C07398F")) == ["First: 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "Second: 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "Order: the first sorts before the second", "Time: the second is 179,733,421.106 s later"]
expect List.drop_first(lines(update(init(0), 1, "compare 01FWHE4YDGFK1SHH6W1G60EECF 017f22e279b07cc398c4dc0c0c07398f")), 2) == ["Order: the same 128-bit value", "Time: both at 2022-02-22T19:22:22.000Z"]
expect List.get(lines(update(init(0), 1, "compare 1EC9414C-232A-6B00-B3C8-9F6BDECED846 01AN4Z07BY79KA1307SR9X4MV3")), 3) == Ok("Time: the second is 179,733,421.1060000 s earlier")
expect List.len(lines(update(init(0), 1, "compare 919108f7-52d1-4320-9bac-f847db4148a8 01AN4Z07BY79KA1307SR9X4MV3"))) == 3
expect lines(update(init(0), 1, "sort 919108f7-52d1-4320-9bac-f847db4148a8 017F22E2-79B0-7CC3-98C4-DC0C0C07398F 01AN4Z07BY79KA1307SR9X4MV3 00000000-0000-0000-0000-000000000000")) == ["Sorted 4 identifiers:", "1. 00000000-0000-0000-0000-000000000000 (nil UUID)", "2. 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "3. 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)", "4. 919108f7-52d1-4320-9bac-f847db4148a8 (UUID v4)"]
expect lines(update(init(0), 1, "sort 01FWHE4YDGFK1SHH6W1G60EECF 017f22e2-79b0-7cc3-98c4-dc0c0c07398f")) == ["Sorted 2 identifiers:", "1. 01FWHE4YDGFK1SHH6W1G60EECF (ULID)", "2. 017f22e2-79b0-7cc3-98c4-dc0c0c07398f (UUID v7)"]
# Malformed input is a typed error that keeps the previous result.
inspected = update(init(0), 1, "example")
expect {
    bad = ["inspect", "inspect 01AN4Z07BY79KA1307SR9X4MV3 01AN4Z07BY79KA1307SR9X4MV3", "inspect 81AN4Z07BY79KA1307SR9X4MV3",
        "inspect 01AN4Z07BY79KA1307SR9X4MVU", "inspect 919108f7-52d1-4320-9bac-f847db4148a", "inspect 919108f7-52d1-4320-9bac-f847db4148ag",
        "inspect 919108f752d1-4320-9bac-f847db4148a8-", "compare 01AN4Z07BY79KA1307SR9X4MV3", "sort 01AN4Z07BY79KA1307SR9X4MV3",
        "sort 0 1", "lookup 01AN4Z07BY79KA1307SR9X4MV3", "save now", "forget all", "inspect {919108f7-52d1-4320-9bac-f847db4148a8"]
    List.all(bad, |cmd| {
        after = update(inspected, 1, cmd)
        !after.ok and lines(after) == lines(inspected) and after.mode == "inspect"
    })
}
expect update(init(0), 1, "inspect xyz").message == "xyz is not a UUID or ULID. A UUID has 32 hex digits, usually as 8-4-4-4-12; a ULID has 26 Crockford base-32 characters and starts with 0 to 7."
expect {
    nine = List.repeat("01AN4Z07BY79KA1307SR9X4MV3", 9)
    update(init(0), 1, "sort ${Str.join_with(nine, " ")}").message == "Enter sort and 2 to 8 identifiers."
}
expect !update(init(0), 1, Str.from_utf8_lossy(List.repeat(97, 401))).ok and !update(init(0), 1, "inspect a\nb").ok
expect update(init(0), 1, "").ok == Bool.False and lines(init(0)) == [] and init(0).ok
expect update(inspected, 1, "help").message == help and update(inspected, 1, "reset") == init(0)
# Saving, refusing duplicates and the ninth identifier, and forgetting.
two_saved = List.fold(["save", "inspect 919108f7-52d1-4320-9bac-f847db4148a8", "save", "save"], inspected, |m, cmd| update(m, 1, cmd))
expect List.len(two_saved.saved) == 2 and !two_saved.ok and two_saved.message == "That identifier is already saved."
expect List.drop_first(lines(two_saved), 4) == ["Saved identifiers:", "1. 01AN4Z07BY79KA1307SR9X4MV3 (ULID)", "2. 919108f7-52d1-4320-9bac-f847db4148a8 (UUID v4)"]
expect !update(init(0), 1, "save").ok and update(two_saved, 1, "forget").saved == []
expect !update(update(init(0), 1, "sort 0000000000000000000000000Z 0000000000000000000000000Y"), 1, "save").ok
expect {
    tails = ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
    full = List.fold(tails, init(0), |m, t| update(update(m, 1, "inspect 0000000000000000000000000${t}"), 1, "save"))
    List.len(full.saved) == 8 and !full.ok and full.message == "Up to 8 identifiers can be saved. Enter forget to clear them."
}
# Snapshots are the commands that rebuild the state.
expect snapshot_body(two_saved) == "inspect 01AN4Z07BY79KA1307SR9X4MV3;save;inspect 919108f7-52d1-4320-9bac-f847db4148a8;save;inspect 919108f7-52d1-4320-9bac-f847db4148a8"
expect restore_body(snapshot_body(two_saved)).saved == two_saved.saved and lines(restore_body(snapshot_body(two_saved))) == lines(two_saved)
expect {
    sorted = update(init(0), 1, "sort 919108F752D143209BACF847DB4148A8 01an4z07by79ka1307sr9x4mv3")
    snapshot_body(sorted) == "sort 919108f7-52d1-4320-9bac-f847db4148a8 01AN4Z07BY79KA1307SR9X4MV3" and lines(restore_body(snapshot_body(sorted))) == lines(sorted)
}
expect snapshot_body(init(0)) == "" and restore_body("") == init(0) and restore_body("inspect nope") == init(0) and restore_body("inspect 919108F7-52D1-4320-9BAC-F847DB4148A8") == init(0)
expect restore_body("forget;inspect 01AN4Z07BY79KA1307SR9X4MV3") == init(0)
