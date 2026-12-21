import kit.Commands
import kit.Panel
import qr.Qr
import Blake3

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

## One shared file. A fixture drop holds `size` bytes in the BLAKE3 test
## vector pattern (byte i is i mod 251); a text drop holds `text`.
Drop : {
    name : Str,
    size : U64,
    fixture : Bool,
    text : Str,
    digest : Str,
    created : U64,
    ttl : U64,
    limit : U64,
    downloads : U64,
    revoked : Bool,
}

## `clock` counts seconds since the session started; `wait` moves it on.
Model : { drops : List(Drop), clock : U64, lines : List(Str), message : Str, ok : Bool }

title = "File Drop"
app_id = "file-drop-share"
help = "Enter drop and a file name, its size and optionally a lifetime and a download limit, like drop report.bin 1MB 1h 3, or text and a name and the words to share. Then use get with the ticket, wait to move the clock on, revoke, list or qr."

max_size : U64
max_size = 1048576

max_drops : U64
max_drops = 50

max_clock : U64
max_clock = 31536000

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

init : U64 -> Model
init = |_seed| { drops: [], clock: 0, lines: [], message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => fail(model, "Use at most 160 UTF-8 bytes. Enter help for an example.")
    Multiline => fail(model, Commands.multiline_message)
    Help => { ..model, ok: Bool.True, message: "Each drop gets a ticket, a BLAKE3 digest of its bytes, a lifetime from 1 minute to 7 days (1h by default) and a download limit from 1 to 100 (3 by default). Every download hashes the bytes again and must match the ticket. Transfers are modelled on this device; nothing is sent. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

example : Model -> Model
example = |model| apply(model, ["drop", "report.bin", "1MB", "1h", "3"])

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

show : Model, List(Str), Str -> Model
show = |model, result, message| { ..model, lines: result, ok: Bool.True, message }

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "drop" => drop_fixture(model, words)
    "text" => drop_text(model, words)
    "get" => get(model, words)
    "wait" => wait(model, words)
    "revoke" => revoke(model, words)
    "list" => if List.len(words) == 1 { show(model, list_lines(model), list_message(model)) } else { fail(model, "Enter list on its own.") }
    "qr" => show_qr(model, words)
    _ => fail(model, help)
}

drop_fixture : Model, List(Str) -> Model
drop_fixture = |model, words| {
    count = List.len(words)
    size = parse_size(arg(words, 2))
    ttl = if count >= 4 { parse_duration(arg(words, 3)) } else { Ok(3600) }
    limit = if count == 5 { parse_count(arg(words, 4)) } else { Ok(3) }
    if count < 3 or count > 5 {
        fail(model, "Enter drop, a file name and its size, then optionally a lifetime and a download limit, like drop report.bin 1MB 1h 3.")
    } else {
        match size {
            Err(_) => fail(model, "Give the size in bytes from 0 to 1 MiB, like 2048, 64KB, 1MB or 1MiB.")
            Ok(bytes) => match ttl {
                Err(_) => fail(model, "Give a lifetime from 1m to 7d, like 30m, 1h or 2d.")
                Ok(seconds) => match limit {
                    Err(_) => fail(model, "Give a download limit from 1 to 100.")
                    Ok(most) => add_drop(model, arg(words, 1), bytes, "", seconds, most)
                }
            }
        }
    }
}

drop_text : Model, List(Str) -> Model
drop_text = |model, words| {
    if List.len(words) < 3 {
        fail(model, "Enter text, a file name and the words to share, like text note.txt meet at noon.")
    } else {
        add_drop(model, arg(words, 1), 0, Str.join_with(List.drop_first(words, 2), " "), 3600, 3)
    }
}

add_drop : Model, Str, U64, Str, U64, U64 -> Model
add_drop = |model, name, size, text, ttl, limit| {
    name_bytes = Str.count_utf8_bytes(name)
    if name_bytes == 0 or name_bytes > 64 {
        fail(model, "Use a file name of 1 to 64 bytes.")
    } else if List.len(model.drops) >= max_drops {
        fail(model, "This session holds at most 50 drops. Enter reset to start again.")
    } else {
        fixture = text == ""
        bytes = if fixture { size } else { Str.count_utf8_bytes(text) }
        item = {
            name,
            size: bytes,
            fixture,
            text,
            digest: content_digest(fixture, bytes, text),
            created: model.clock,
            ttl,
            limit,
            downloads: 0,
            revoked: Bool.False,
        }
        index = List.len(model.drops) + 1
        ticket = ticket_of(index, item)
        dropped = { ..model, drops: List.append(model.drops, item) }
        show(
            dropped,
            [
                "Ticket ${ticket} for ${name}, ${bytes_text(bytes)}",
                "BLAKE3 ${item.digest}",
                "Open for ${duration(ttl)}, ${downloads_text(limit)} allowed",
            ],
            "Share the ticket, or enter qr ${ticket} for a QR code. Transfers are modelled on this device; nothing is sent.",
        )
    }
}

## The BLAKE3 digest of the drop's bytes, hashed from the content itself.
content_digest : Bool, U64, Str -> Str
content_digest = |fixture, size, text| {
    if fixture { Blake3.hash(size, fixture_byte) } else { Blake3.hash_bytes(Str.to_utf8(text)) }
}

fixture_byte : U64 -> U8
fixture_byte = |i| (i % 251).to_u8_wrap()

## A ticket names the drop's place in the session and the first eight hex
## digits of its digest, so a stale or mistyped ticket cannot match.
ticket_of : U64, Drop -> Str
ticket_of = |index, item| "d${index.to_str()}-${Str.from_utf8_lossy(List.take_first(Str.to_utf8(item.digest), 8))}"

## The drop that `ticket` names, with its place in the list.
find : Model, Str -> Try({ index : U64, item : Drop }, [NoTicket])
find = |model, ticket| {
    bytes = Str.to_utf8(ticket)
    digits = List.take_first(List.drop_first(bytes, 1), dash_at(bytes, 1) - 1)
    match U64.from_str(Str.from_utf8_lossy(digits)) {
        Ok(place) if place >= 1 and List.first(bytes) == Ok(100) => match List.get(model.drops, place - 1) {
            Ok(item) if ticket_of(place, item) == ticket => Ok({ index: place - 1, item })
            _ => Err(NoTicket)
        }
        _ => Err(NoTicket)
    }
}

dash_at : List(U8), U64 -> U64
dash_at = |bytes, i| match List.get(bytes, i) {
    Ok(45) => i
    Ok(_) => dash_at(bytes, i + 1)
    Err(_) => i
}

## Why the drop cannot be downloaded now, if it cannot.
refusal : Model, Str, Drop -> Try(Str, [Open])
refusal = |model, ticket, item| {
    if item.revoked {
        Ok("Ticket ${ticket} was revoked, so it is refused.")
    } else if model.clock >= item.created + item.ttl {
        Ok("Ticket ${ticket} expired ${duration(item.ttl)} after it was dropped, so it is refused.")
    } else if item.downloads >= item.limit {
        Ok("Ticket ${ticket} has used all ${downloads_text(item.limit)}, so it is refused.")
    } else {
        Err(Open)
    }
}

get : Model, List(Str) -> Model
get = |model, words| {
    ticket = arg(words, 1)
    expected = arg(words, 2)
    if List.len(words) < 2 or List.len(words) > 3 {
        fail(model, "Enter get and a ticket, optionally followed by the BLAKE3 digest you expect, like get d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => match refusal(model, ticket, found.item) {
                Ok(reason) => fail(model, reason)
                Err(Open) => {
                    item = found.item
                    received = content_digest(item.fixture, item.size, item.text)
                    if received != item.digest {
                        fail(model, "The received bytes do not match the ticket's BLAKE3 digest, so the download is refused.")
                    } else if expected != "" and expected != received {
                        fail(model, "The bytes hash to ${received}, not the digest you gave, so the download is refused.")
                    } else {
                        used = item.downloads + 1
                        drops = List.set(model.drops, found.index, { ..item, downloads: used }) ?? model.drops
                        left = item.limit - used
                        status = if left == 0 {
                            "${used.to_str()} of ${downloads_text(item.limit)} used; the drop is now closed"
                        } else {
                            "${used.to_str()} of ${downloads_text(item.limit)} used, ${left.to_str()} left, open for ${duration(item.created + item.ttl - model.clock)} more"
                        }
                        show(
                            { ..model, drops },
                            ["Downloaded ${item.name}, ${bytes_text(item.size)}, with ticket ${ticket}", "BLAKE3 verified ${received}", status],
                            "The digest of the received bytes matches the ticket.",
                        )
                    }
                }
            }
        }
    }
}

wait : Model, List(Str) -> Model
wait = |model, words| {
    if List.len(words) != 2 {
        fail(model, "Enter wait and a time, like wait 30m.")
    } else {
        match parse_span(arg(words, 1)) {
            Ok(seconds) if model.clock + seconds <= max_clock => {
                moved = { ..model, clock: model.clock + seconds }
                show(moved, list_lines(moved), "Session time is now ${duration_or_zero(moved.clock)}.")
            }
            Ok(_) => fail(model, "A session can run for at most 365 days.")
            Err(_) => fail(model, "Give a time from 1s to 365d, like 45s, 30m, 1h or 2d.")
        }
    }
}

revoke : Model, List(Str) -> Model
revoke = |model, words| {
    ticket = arg(words, 1)
    if List.len(words) != 2 {
        fail(model, "Enter revoke and a ticket, like revoke d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => {
                item = found.item
                if item.revoked {
                    fail(model, "Ticket ${ticket} is already revoked.")
                } else {
                    revoked = { ..model, drops: List.set(model.drops, found.index, { ..item, revoked: Bool.True }) ?? model.drops }
                    show(revoked, list_lines(revoked), "Ticket ${ticket} is revoked; later downloads are refused.")
                }
            }
        }
    }
}

show_qr : Model, List(Str) -> Model
show_qr = |model, words| {
    ticket = arg(words, 1)
    if List.len(words) != 2 {
        fail(model, "Enter qr and a ticket, like qr d1-5e82c663.")
    } else {
        match find(model, ticket) {
            Err(NoTicket) => fail(model, "No drop in this session has the ticket ${ticket}. Enter list to see the tickets.")
            Ok(found) => {
                item = found.item
                uri = "id://drop/${ticket}?blake3=${item.digest}"
                match Qr.encode(uri, M) {
                    Ok(matrix) => show(model, List.append(Str.split_on(Qr.to_halfblock(matrix), "\n"), uri), "Scan the code to receive ${item.name}.")
                    Err(_) => fail(model, "The ticket could not be drawn as a QR code.")
                }
            }
        }
    }
}

list_message : Model -> Str
list_message = |model| if List.is_empty(model.drops) { "No drops yet. ${help}" } else { "Session time ${duration_or_zero(model.clock)}." }

list_lines : Model -> List(Str)
list_lines = |model| List.map_with_index(model.drops, |item, i| {
    ticket = ticket_of(i + 1, item)
    state = match refusal(model, ticket, item) {
        Err(Open) => "${(item.limit - item.downloads).to_str()} of ${downloads_text(item.limit)} left, open for ${duration(item.created + item.ttl - model.clock)} more"
        Ok(_) if item.revoked => "revoked"
        Ok(_) if item.downloads >= item.limit => "closed after ${downloads_text(item.limit)}"
        Ok(_) => "expired"
    }
    "${ticket} ${item.name}: ${state}"
})

## Sizes like 2048, 64KB, 1MB, 1KiB or 1MiB, up to 1 MiB.
parse_size : Str -> Try(U64, [BadSize])
parse_size = |text| {
    bytes = Str.to_utf8(text)
    split = digits_end(bytes, 0)
    unit = match Str.from_utf8_lossy(List.drop_first(bytes, split)) {
        "" | "B" | "b" => Ok(1)
        "KB" | "kB" | "kb" => Ok(1000)
        "MB" | "mb" => Ok(1000000)
        "KiB" | "kib" => Ok(1024)
        "MiB" | "mib" => Ok(1048576)
        _ => Err(BadSize)
    }
    match unit {
        Ok(scale) => match number(bytes, split) {
            Ok(n) if n <= max_size / scale => Ok(n * scale)
            _ => Err(BadSize)
        }
        Err(_) => Err(BadSize)
    }
}

## Lifetimes from 1 minute to 7 days.
parse_duration : Str -> Try(U64, [BadDuration])
parse_duration = |text| match parse_span(text) {
    Ok(seconds) if seconds >= 60 and seconds <= 604800 => Ok(seconds)
    _ => Err(BadDuration)
}

## Spans like 45s, 30m, 2h or 3d, from 1 second to 365 days.
parse_span : Str -> Try(U64, [BadDuration])
parse_span = |text| {
    bytes = Str.to_utf8(text)
    split = digits_end(bytes, 0)
    unit = match Str.from_utf8_lossy(List.drop_first(bytes, split)) {
        "s" => Ok(1)
        "m" => Ok(60)
        "h" => Ok(3600)
        "d" => Ok(86400)
        _ => Err(BadDuration)
    }
    match unit {
        Ok(scale) => match number(bytes, split) {
            Ok(n) if n >= 1 and n <= max_clock / scale => Ok(n * scale)
            _ => Err(BadDuration)
        }
        Err(_) => Err(BadDuration)
    }
}

parse_count : Str -> Try(U64, [BadCount])
parse_count = |text| match number(Str.to_utf8(text), Str.count_utf8_bytes(text)) {
    Ok(n) if n >= 1 and n <= 100 => Ok(n)
    _ => Err(BadCount)
}

## The whole number in the first `split` bytes: one to seven digits.
number : List(U8), U64 -> Try(U64, [BadNumber])
number = |bytes, split| {
    if split == 0 or split > 7 or digits_end(bytes, 0) < split {
        Err(BadNumber)
    } else {
        match U64.from_str(Str.from_utf8_lossy(List.take_first(bytes, split))) {
            Ok(n) => Ok(n)
            Err(_) => Err(BadNumber)
        }
    }
}

digits_end : List(U8), U64 -> U64
digits_end = |bytes, i| match List.get(bytes, i) {
    Ok(b) if b >= 48 and b <= 57 => digits_end(bytes, i + 1)
    _ => i
}

bytes_text : U64 -> Str
bytes_text = |n| if n == 1 { "1 byte" } else { "${grouped(n)} bytes" }

grouped : U64 -> Str
grouped = |n| {
    if n < 1000 {
        n.to_str()
    } else {
        rest = n % 1000
        pad = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        "${grouped(n / 1000)},${pad}${rest.to_str()}"
    }
}

downloads_text : U64 -> Str
downloads_text = |n| if n == 1 { "1 download" } else { "${n.to_str()} downloads" }

## A positive span as its two largest units, like 1h, 59m 30s or 2d 3h.
duration : U64 -> Str
duration = |s| {
    days = s / 86400
    hours = s % 86400 / 3600
    minutes = s % 3600 / 60
    seconds = s % 60
    if days > 0 {
        join_units(days, "d", hours, "h")
    } else if hours > 0 {
        join_units(hours, "h", minutes, "m")
    } else if minutes > 0 {
        join_units(minutes, "m", seconds, "s")
    } else {
        "${seconds.to_str()}s"
    }
}

duration_or_zero : U64 -> Str
duration_or_zero = |s| if s == 0 { "0s" } else { duration(s) }

join_units : U64, Str, U64, Str -> Str
join_units = |big, big_unit, minor, small_unit| {
    if minor == 0 { "${big.to_str()}${big_unit}" } else { "${big.to_str()}${big_unit} ${minor.to_str()}${small_unit}" }
}

## The state as lines: the session clock, one line per drop and the view.
## Restore hashes every drop again and refuses a snapshot whose bytes no
## longer match their digest.
snapshot : Model -> Str
snapshot = |model| {
    drops = List.map(model.drops, |item| {
        common = "${item.created.to_str()} ${item.ttl.to_str()} ${item.limit.to_str()} ${item.downloads.to_str()} ${flag(item.revoked)} ${item.digest}"
        if item.fixture { "drop ${item.name} ${item.size.to_str()} ${common}" } else { "text ${item.name} ${common} ${item.text}" }
    })
    view_lines = List.map(model.lines, |line| "line ${line}")
    head = ["file-drop-share 1", "clock ${model.clock.to_str()}"]
    tail = List.concat(["ok ${flag(model.ok)}", "message ${model.message}"], view_lines)
    Str.join_with(List.concat(List.concat(head, drops), tail), "\n")
}

flag : Bool -> Str
flag = |b| if b { "1" } else { "0" }

restore : Str -> Model
restore = |text| {
    rows = Str.split_on(text, "\n")
    if Str.count_utf8_bytes(text) > 65536 or List.first(rows) != Ok("file-drop-share 1") {
        init(0)
    } else {
        parsed = List.fold(List.drop_first(rows, 1), Ok({ ..init(0), lines: [] }), |acc, row| match acc {
            Ok(model) => restore_row(model, row)
            Err(e) => Err(e)
        })
        match parsed {
            Ok(model) if snapshot(model) == text => model
            _ => init(0)
        }
    }
}

restore_row : Model, Str -> Try(Model, [BadSnapshot])
restore_row = |model, row| {
    words = Str.split_on(row, " ")
    rest = Str.join_with(List.drop_first(words, 1), " ")
    match arg(words, 0) {
        "clock" => match U64.from_str(rest) {
            Ok(n) if n <= max_clock => Ok({ ..model, clock: n })
            _ => Err(BadSnapshot)
        }
        "drop" => restore_drop(model, arg(words, 1), arg(words, 2), List.drop_first(words, 3), "")
        "text" => restore_drop(model, arg(words, 1), "0", List.take_first(List.drop_first(words, 2), 6), Str.join_with(List.drop_first(words, 8), " "))
        "ok" => Ok({ ..model, ok: rest == "1" })
        "message" => Ok({ ..model, message: rest })
        "line" => Ok({ ..model, lines: List.append(model.lines, rest) })
        _ => Err(BadSnapshot)
    }
}

restore_drop : Model, Str, Str, List(Str), Str -> Try(Model, [BadSnapshot])
restore_drop = |model, name, size_text, fields, text| {
    fixture = text == ""
    values = List.map(List.take_first(fields, 4), |f| U64.from_str(f) ?? (max_clock + 1))
    created = List.get(values, 0) ?? (max_clock + 1)
    ttl = List.get(values, 1) ?? 0
    limit = List.get(values, 2) ?? 0
    downloads = List.get(values, 3) ?? max_clock
    size = if fixture { U64.from_str(size_text) ?? (max_size + 1) } else { Str.count_utf8_bytes(text) }
    digest = arg(fields, 5)
    sane = List.len(fields) == 6 and created <= model.clock and ttl >= 60 and ttl <= 604800 and limit >= 1 and limit <= 100 and downloads <= limit and size <= max_size
    name_ok = Str.count_utf8_bytes(name) >= 1 and Str.count_utf8_bytes(name) <= 64
    if !sane or !name_ok or List.len(model.drops) >= max_drops or content_digest(fixture, size, text) != digest {
        Err(BadSnapshot)
    } else {
        item = { name, size, fixture, text, digest, created, ttl, limit, downloads, revoked: arg(fields, 4) == "1" }
        Ok({ ..model, drops: List.append(model.drops, item) })
    }
}

## The golden fixture: 1,000,000 bytes in the test vector pattern hash to
## 5e82c663..., the value an independent BLAKE3 implementation checked
## against the published vectors computes (see test-web.mjs).
golden = "5e82c663d164c54e4fcdfcd70e3ca464662228bdbad45cce2e0c2bff999064ef"

expect {
    dropped = example(init(0))
    lines(dropped) == ["Ticket d1-5e82c663 for report.bin, 1,000,000 bytes", "BLAKE3 ${golden}", "Open for 1h, 3 downloads allowed"]
}

expect {
    one = update(example(init(0)), 1, "get d1-5e82c663")
    two = update(one, 1, "get d1-5e82c663 ${golden}")
    restored = restore(snapshot(two))
    third = update(restored, 1, "get d1-5e82c663")
    fourth = update(third, 1, "get d1-5e82c663")
    lines(two) == ["Downloaded report.bin, 1,000,000 bytes, with ticket d1-5e82c663", "BLAKE3 verified ${golden}", "2 of 3 downloads used, 1 left, open for 1h more"]
    and restored == two
    and lines(third) == ["Downloaded report.bin, 1,000,000 bytes, with ticket d1-5e82c663", "BLAKE3 verified ${golden}", "3 of 3 downloads used; the drop is now closed"]
    and !fourth.ok
    and fourth.message == "Ticket d1-5e82c663 has used all 3 downloads, so it is refused."
    and lines(fourth) == lines(third)
}

## Smaller drops keep the other checks quick: 4 KiB in the same pattern is
## a published test vector.
small : Model
small = update(init(0), 1, "drop report.bin 4KiB")

vector_4096 = "015094013f57a5277b59d8475c0501042c0b642e531b0a1c8f58d2163229e969"

expect lines(small) == ["Ticket d1-01509401 for report.bin, 4,096 bytes", "BLAKE3 ${vector_4096}", "Open for 1h, 3 downloads allowed"]

# The lease runs out exactly at its lifetime.
expect {
    dropped = small
    almost = update(dropped, 1, "wait 59m")
    late = update(update(almost, 1, "wait 1m"), 1, "get d1-01509401")
    lines(update(almost, 1, "get d1-01509401")) == ["Downloaded report.bin, 4,096 bytes, with ticket d1-01509401", "BLAKE3 verified ${vector_4096}", "1 of 3 downloads used, 2 left, open for 1m more"]
    and late.message == "Ticket d1-01509401 expired 1h after it was dropped, so it is refused."
}

# An empty file has the published empty-input digest.
expect {
    empty = update(init(0), 1, "drop empty.txt 0 10m 1")
    lines(empty) == ["Ticket d1-af1349b9 for empty.txt, 0 bytes", "BLAKE3 af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262", "Open for 10m, 1 download allowed"]
}

expect lines(update(init(0), 1, "text note.txt abc")) == ["Ticket d1-6437b3ac for note.txt, 3 bytes", "BLAKE3 6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85", "Open for 1h, 3 downloads allowed"]

# Errors keep the previous result and change nothing.
expect {
    dropped = small
    bad = [
        "drop big.bin 2MB",
        "drop big.bin 1048577",
        "drop a.bin 1MB 30s",
        "drop a.bin 1MB 8d",
        "drop a.bin 1MB 1h 0",
        "drop a.bin 1MB 1h 101",
        "drop a.bin 1.5MB",
        "drop a.bin",
        "get d1-00000000",
        "get d2-5e82c663",
        "get 1",
        "get d1-01509401 af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
        "revoke d9-5e82c663",
        "wait 366d",
        "wait soon",
        "",
        "fly",
    ]
    List.all(bad, |command| {
        after = update(dropped, 1, command)
        !after.ok and after.drops == dropped.drops and lines(after) == lines(dropped)
    })
}

expect {
    revoked = update(small, 1, "revoke d1-01509401")
    lines(revoked) == ["d1-01509401 report.bin: revoked"]
    and update(revoked, 1, "get d1-01509401").message == "Ticket d1-01509401 was revoked, so it is refused."
}

expect {
    shown = update(small, 1, "qr d1-01509401")
    List.last(lines(shown)) == Ok("id://drop/d1-01509401?blake3=${vector_4096}") and List.len(lines(shown)) > 20
}

# A snapshot whose bytes no longer match the digest does not restore.
expect {
    saved = snapshot(update(init(0), 1, "text note.txt abc"))
    restore(Str.join_with(Str.split_on(saved, " abc\n"), " abd\n")) == init(0)
    and restore(saved) == update(init(0), 1, "text note.txt abc")
}
