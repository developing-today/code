import kit.Commands
import kit.Panel
import encoding.Base64
import json.JsonText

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

## `token` is the last token that decoded, `now` the moment that expiry is
## checked against, in Unix seconds, and `lines` the decoded view of both.
Model : { token : Str, now : [Unset, At(U64)], lines : List(Str), message : Str, ok : Bool }

title = "JWT Structure Inspector"
app_id = "jwt-inspect"
help = "Enter decode and a JWT to see its header and payload as JSON and what each claim means. Enter now and a date, like now 2026-12-15, now 2026-12-15T08:30:00Z or now 1797292800, to check expiry against it. Signatures are never verified."

limit : U64
limit = 4096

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

init : U64 -> Model
init = |_seed| { token: "", now: Unset, lines: [], message: help, ok: Bool.True }

## The fixture token: HS256, sub 1234567890, issued 2018-01-18, expiring
## at the start of 2030.
sample = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyLCJleHAiOjE4OTM0NTYwMDB9.oK1nM9o8WfLxfojNxqW5jOgIUWW6XjhdXDzHgq7TyaA"

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => fail(model, "Use at most 4096 bytes. Enter help for an example.")
    Multiline => fail(model, "Paste the token on one line.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => apply(apply(model, ["now", "2026-12-15"]), ["decode", sample])
    Submit(words) => apply(model, words)
}

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "decode" => {
        token = if Commands.arg(words, 1) == "Bearer" { Commands.arg(words, 2) } else { Commands.arg(words, 1) }
        extra = if Commands.arg(words, 1) == "Bearer" { 3 } else { 2 }
        if token == "" {
            fail(model, "Enter decode and the token, like decode ${sample}.")
        } else if List.len(words) > extra {
            fail(model, "A JWT has no spaces: paste it as one word.")
        } else {
            show({ ..model, token }, model)
        }
    }
    "now" => match moment(Commands.arg(words, 1)) {
        Ok(seconds) => if List.len(words) > 2 { fail(model, "Give now one date, like now 2026-12-15.") } else { show({ ..model, now: At(seconds) }, model) }
        Err(_) => fail(model, "Give now a date from 1970 to 9999 as 2026-12-15 or 2026-12-15T08:30:00Z, or Unix seconds like 1797292800.")
    }
    _ => fail(model, help)
}

## Decode `next.token` against `next.now`, or keep `before` and explain.
show : Model, Model -> Model
show = |next, before| {
    if next.token == "" {
        { ..next, lines: [], ok: Bool.True, message: "Now is ${date_time(now_seconds(next.now))}. Enter decode and a token to check it." }
    } else {
        match inspect(next.token, next.now) {
            Ok(view_of) => { ..next, lines: view_of.lines, ok: Bool.True, message: view_of.message }
            Err(message) => fail(before, message)
        }
    }
}

now_seconds : [Unset, At(U64)] -> U64
now_seconds = |now| match now {
    At(seconds) => seconds
    Unset => 0
}

inspect : Str, [Unset, At(U64)] -> Try({ lines : List(Str), message : Str }, Str)
inspect = |token, now| {
    parts = Str.split_on(token, ".")
    match parts {
        [head, body, signature] => {
            body_start = Str.count_utf8_bytes(head) + 2
            sig_start = body_start + Str.count_utf8_bytes(body) + 1
            match (part(head, "header", 1, 1), part(body, "payload", 2, body_start)) {
                (Err(message), _) => Err(message)
                (_, Err(message)) => Err(message)
                (Ok(header), Ok(payload)) => match Base64.decode_url(signature) {
                    Err(problem) => Err(base64_problem("signature", 3, sig_start, signature, problem))
                    Ok(sig_bytes) => Ok(describe(header, payload, List.len(sig_bytes), now))
                }
            }
        }
        _ => Err("A JWT has three parts separated by dots, header.payload.signature; this has ${List.len(parts).to_str()}.")
    }
}

## A decoded part: its JSON text, pretty lines and members.
Part : { lines : List(Str), members : List({ key : Str, value : Str }) }

part : Str, Str, U64, U64 -> Try(Part, Str)
part = |segment, label, index, start| match Base64.decode_url(segment) {
    Err(problem) => Err(base64_problem(label, index, start, segment, problem))
    Ok(bytes) => match Str.from_utf8(bytes) {
        Err(_) => Err("The ${label} (part ${index.to_str()}) decodes to bytes that are not UTF-8 text.")
        Ok(text) => match JsonText.format(text) {
            Err(e) => Err("The ${label} (part ${index.to_str()}) is not JSON: ${e.why} at position ${e.at.to_str()} of its decoded text.")
            Ok(pretty) => {
                found = JsonText.members(text)
                if List.first(pretty) == Ok("{") or List.first(pretty) == Ok("{}") {
                    Ok({ lines: pretty, members: found })
                } else {
                    Err("The ${label} (part ${index.to_str()}) is JSON but not an object.")
                }
            }
        }
    }
}

base64_problem : Str, U64, U64, Str, [InvalidChar(U64), BadLength, BadPadding, TrailingBits] -> Str
base64_problem = |label, index, start, segment, problem| {
    name = "The ${label} (part ${index.to_str()})"
    match problem {
        InvalidChar(offset) => {
            bytes = Str.to_utf8(segment)
            c = List.get(bytes, offset) ?? 0
            place = List.len(List.keep_if(List.take_first(bytes, offset), |b| b < 128 or b >= 192)) + 1
            shown = if c >= 33 and c < 127 { "'${Str.from_utf8_lossy([c])}'" } else { "a character outside base64url" }
            "${name} is not base64url: it cannot contain ${shown} at position ${place.to_str()} (character ${(start + place - 1).to_str()} of the token)."
        }
        BadLength => "${name} has ${count(Str.count_utf8_bytes(segment), "character")}, which cannot be whole bytes in base64url: one is missing or extra."
        BadPadding => "${name} has = padding that does not fit, which a JWT should not have."
        TrailingBits => "${name} ends in a character whose unused bits are not zero, so it is not base64url of any bytes."
    }
}

value_of : List({ key : Str, value : Str }), Str -> Try(Str, [Missing])
value_of = |members, key| match List.find_first(members, |m| m.key == key) {
    Ok(m) => Ok(m.value)
    Err(_) => Err(Missing)
}

describe : Part, Part, U64, [Unset, At(U64)] -> { lines : List(Str), message : Str }
describe = |header, payload, sig_len, now| {
    alg = JsonText.plain(value_of(header.members, "alg") ?? "\"(none given)\"")
    unsigned = alg == "none"
    signature_line = if sig_len == 0 { "Signature: none" } else { "Signature: ${sig_len.to_str()} bytes, NOT verified" }
    claim_lines = List.fold(claims, [], |acc, claim| match value_of(payload.members, claim.key) {
        Ok(value) => List.append(acc, claim_line(claim.key, claim.meaning, value, now))
        Err(_) => acc
    })
    shown = List.concat(List.concat(List.prepend(header.lines, "Header"), List.prepend(payload.lines, "Payload")), List.concat(List.prepend(claim_lines, "Claims"), [signature_line]))
    expired = match (value_of(payload.members, "exp"), now) {
        (Ok(exp), At(seconds)) => match number(Str.to_utf8(exp)) {
            Ok(limit_at) => seconds >= limit_at
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
    base = if unsigned { "Decoded. This token is unsigned (alg none), so anyone could have made it." } else { "Decoded. The ${alg} signature is NOT verified: anyone can make a token that decodes like this." }
    status = if expired { " It has expired." } else { "" }
    clock = if now == Unset { " Enter now and a date, like now 2026-12-15, to check expiry." } else { "" }
    { lines: shown, message: "${base}${status}${clock}" }
}

claims : List({ key : Str, meaning : Str })
claims = [
    { key: "iss", meaning: "issuer" },
    { key: "sub", meaning: "subject" },
    { key: "aud", meaning: "audience" },
    { key: "exp", meaning: "expiry" },
    { key: "nbf", meaning: "not before" },
    { key: "iat", meaning: "issued at" },
    { key: "jti", meaning: "token ID" },
]

claim_line : Str, Str, Str, [Unset, At(U64)] -> Str
claim_line = |key, meaning, value, now| {
    label = "${key} (${meaning})"
    if key == "exp" or key == "nbf" or key == "iat" {
        match number(Str.to_utf8(value)) {
            Ok(stamp) if stamp < 253402300800 => "${label}: ${timing(key, stamp, now)}"
            _ => "${label}: ${value}, which is not whole Unix seconds up to the year 9999"
        }
    } else {
        "${label}: ${JsonText.plain(value)}"
    }
}

## What a time claim means at `now`. A token is expired at its exp second
## and later (RFC 7519 section 4.1.4), and valid from its nbf second.
timing : Str, U64, [Unset, At(U64)] -> Str
timing = |key, stamp, now| {
    day = date(stamp)
    clock = "at ${time(stamp)} UTC"
    match now {
        Unset => match key {
            "exp" => "expires ${day} ${clock}; set now to check it"
            "nbf" => "valid from ${day} ${clock}; set now to check it"
            _ => "issued ${day} ${clock}"
        }
        At(seconds) => {
            gap = span(stamp, seconds)
            match key {
                "exp" => if seconds >= stamp { "expired ${day}, ${gap} ago; ${clock}" } else { "expires ${day}, not yet expired; ${clock}, in ${gap}" }
                "nbf" => if seconds >= stamp { "valid from ${day}, already valid; ${clock}" } else { "valid from ${day}, not yet valid; ${clock}, in ${gap}" }
                _ => if stamp > seconds { "issued ${day}, which is after now; ${clock}" } else { "issued ${day}, ${gap} ago; ${clock}" }
            }
        }
    }
}

## The distance between two moments in its largest whole unit.
span : U64, U64 -> Str
span = |a, b| {
    gap = if a > b { a - b } else { b - a }
    if gap >= 86400 {
        count(gap / 86400, "day")
    } else if gap >= 3600 {
        count(gap / 3600, "hour")
    } else if gap >= 60 {
        count(gap / 60, "minute")
    } else {
        count(gap, "second")
    }
}

count : U64, Str -> Str
count = |n, unit| if n == 1 { "1 ${unit}" } else { "${n.to_str()} ${unit}s" }

## Civil date from Unix seconds (Howard Hinnant's days-to-civil algorithm).
civil : U64 -> { year : U64, month : U64, day : U64 }
civil = |seconds| {
    z = seconds / 86400 + 719468
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    y = yoe + era * 400
    { year: if m <= 2 { y + 1 } else { y }, month: m, day: d }
}

## Days since 1970-01-01 for a civil date in 1970 or later.
days_from : U64, U64, U64 -> U64
days_from = |year, month, day| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + day - 1
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    era * 146097 + doe - 719468
}

pad2 : U64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

date : U64 -> Str
date = |seconds| {
    c = civil(seconds)
    "${c.year.to_str()}-${pad2(c.month)}-${pad2(c.day)}"
}

time : U64 -> Str
time = |seconds| {
    s = seconds % 86400
    "${pad2(s / 3600)}:${pad2(s % 3600 / 60)}:${pad2(s % 60)}"
}

date_time : U64 -> Str
date_time = |seconds| "${date(seconds)} ${time(seconds)} UTC"

## Unix seconds from 1797292800, 2026-12-15 or 2026-12-15T08:30[:00][Z].
moment : Str -> Try(U64, [Invalid])
moment = |text| {
    bytes = Str.to_utf8(text)
    if !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57) {
        match number(bytes) {
            Ok(seconds) if seconds < 253402300800 and List.len(bytes) <= 12 => Ok(seconds)
            _ => Err(Invalid)
        }
    } else {
        no_zone = if List.last(bytes) == Ok(90) { List.drop_last(bytes, 1) } else { bytes }
        day_part = List.take_first(no_zone, 10)
        clock_part = List.drop_first(no_zone, 11)
        has_clock = List.len(no_zone) > 10
        if List.len(day_part) != 10 or at(day_part, 4) != 45 or at(day_part, 7) != 45 or (has_clock and at(no_zone, 10) != 84) {
            Err(Invalid)
        } else {
            match (number(List.take_first(day_part, 4)), number(List.sublist(day_part, { start: 5, len: 2 })), number(List.sublist(day_part, { start: 8, len: 2 }))) {
                (Ok(year), Ok(month), Ok(day)) if year >= 1970 and month >= 1 and month <= 12 and day >= 1 and day <= month_days(year, month) => {
                    match clock_of(clock_part, has_clock) {
                        Ok(extra) => Ok(days_from(year, month, day) * 86400 + extra)
                        Err(_) => Err(Invalid)
                    }
                }
                _ => Err(Invalid)
            }
        }
    }
}

at : List(U8), U64 -> U8
at = |bytes, i| List.get(bytes, i) ?? 0

number : List(U8) -> Try(U64, [Invalid])
number = |bytes| if !List.is_empty(bytes) and List.len(bytes) <= 18 and List.all(bytes, |b| b >= 48 and b <= 57) { Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())) } else { Err(Invalid) }

## Seconds into the day from HH:MM or HH:MM:SS.
clock_of : List(U8), Bool -> Try(U64, [Invalid])
clock_of = |bytes, has_clock| {
    if !has_clock {
        Ok(0)
    } else if (List.len(bytes) == 5 or List.len(bytes) == 8) and at(bytes, 2) == 58 and (List.len(bytes) == 5 or at(bytes, 5) == 58) {
        seconds_part = if List.len(bytes) == 8 { number(List.sublist(bytes, { start: 6, len: 2 })) } else { Ok(0) }
        match (number(List.take_first(bytes, 2)), number(List.sublist(bytes, { start: 3, len: 2 })), seconds_part) {
            (Ok(h), Ok(m), Ok(s)) if h < 24 and m < 60 and s < 60 => Ok(h * 3600 + m * 60 + s)
            _ => Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
}

month_days : U64, U64 -> U64
month_days = |year, month| {
    leap = (year % 4 == 0 and year % 100 != 0) or year % 400 == 0
    if month == 2 {
        if leap { 29 } else { 28 }
    } else if month == 4 or month == 6 or month == 9 or month == 11 {
        30
    } else {
        31
    }
}

## The token, the clock and the last message; the view is rebuilt from the
## first two.
snapshot : Model -> Str
snapshot = |model| {
    now_line = match model.now {
        At(seconds) => "now ${seconds.to_str()}"
        Unset => "now unset"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    Str.join_with(["jwt-inspect 1", now_line, "token ${model.token}", ok_line, "message ${model.message}"], "\n")
}

restore : Str -> Model
restore = |text| {
    rows = Str.split_on(text, "\n")
    rebuilt = match rows {
        ["jwt-inspect 1", now_line, token_line, ok_line, message_line] => {
            with_now = if now_line == "now unset" { Ok(init(0)) } else {
                match moment(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(now_line), 4))) {
                    Ok(seconds) if Str.starts_with(now_line, "now ") => Ok({ ..init(0), now: At(seconds) })
                    _ => Err(Invalid)
                }
            }
            token = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(token_line), 6))
            match with_now {
                Ok(clocked) if Str.starts_with(token_line, "token ") and Str.starts_with(message_line, "message ") and (ok_line == "ok 1" or ok_line == "ok 0") => {
                    decoded = if token == "" { Ok(clocked) } else {
                        match inspect(token, clocked.now) {
                            Ok(view_of) => Ok({ ..clocked, token, lines: view_of.lines })
                            Err(_) => Err(Invalid)
                        }
                    }
                    match decoded {
                        Ok(state) => Ok({ ..state, ok: ok_line == "ok 1", message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)) })
                        Err(_) => Err(Invalid)
                    }
                }
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text => state
        _ => init(0)
    }
}

fixture = update(update(init(0), 1, "now 2026-12-15"), 1, "decode ${sample}")

# The issue's worked example: exp 1893456000 seen on 2026-12-15.
expect {
    shown = lines(fixture)
    List.contains(shown, "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days")
    and fixture.ok
    and fixture.message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this."
}

expect lines(fixture) == [
    "Header",
    "{",
    "  \"alg\": \"HS256\",",
    "  \"typ\": \"JWT\"",
    "}",
    "Payload",
    "{",
    "  \"sub\": \"1234567890\",",
    "  \"name\": \"John Doe\",",
    "  \"iat\": 1516239022,",
    "  \"exp\": 1893456000",
    "}",
    "Claims",
    "sub (subject): 1234567890",
    "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days",
    "iat (issued at): issued 2018-01-18, 3252 days ago; at 01:30:22 UTC",
    "Signature: 32 bytes, NOT verified",
]

expect lines(update(init(0), 1, "example")) == lines(fixture)

# Expiry is on or after the exp second.
expect {
    at_exp = update(fixture, 1, "now 1893456000")
    List.contains(lines(at_exp), "exp (expiry): expired 2030-01-01, 0 seconds ago; at 00:00:00 UTC")
    and at_exp.message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this. It has expired."
}
expect List.contains(lines(update(fixture, 1, "now 1893455999")), "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1 second")
expect List.contains(lines(update(fixture, 1, "now 2029-12-31T23:00Z")), "exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1 hour")

# Without a clock the times are shown and expiry is left open.
expect {
    loose = update(init(0), 1, "decode Bearer ${sample}")
    List.contains(lines(loose), "exp (expiry): expires 2030-01-01 at 00:00:00 UTC; set now to check it")
    and loose.message == "Decoded. The HS256 signature is NOT verified: anyone can make a token that decodes like this. Enter now and a date, like now 2026-12-15, to check expiry."
}

# A malformed payload names its first bad character, in the part and in
# the whole token, and keeps the previous view.
expect {
    broken = update(fixture, 1, "decode eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIi*iIxMjM0NTY3ODkwIn0.sig")
    !broken.ok and lines(broken) == lines(fixture)
    and broken.message == "The payload (part 2) is not base64url: it cannot contain '*' at position 9 (character 46 of the token)."
}
expect update(init(0), 1, "decode abc.def").message == "A JWT has three parts separated by dots, header.payload.signature; this has 2."
expect update(init(0), 1, "decode e30.eyJhIjo.x").message == "The payload (part 2) is not JSON: unexpected end at position 6 of its decoded text."
expect update(init(0), 1, "decode WzFd.e30.").message == "The header (part 1) is JSON but not an object."
expect update(init(0), 1, "decode e30.e30.a").message == "The signature (part 3) has 1 character, which cannot be whole bytes in base64url: one is missing or extra."

# alg none: an unsigned token.
expect {
    unsigned = update(init(0), 1, "decode eyJhbGciOiJub25lIn0.eyJpc3MiOiJtZSIsImF1ZCI6WyJhIiwiYiJdfQ.")
    unsigned.message == "Decoded. This token is unsigned (alg none), so anyone could have made it. Enter now and a date, like now 2026-12-15, to check expiry."
    and List.contains(lines(unsigned), "iss (issuer): me")
    and List.contains(lines(unsigned), "aud (audience): [\"a\",\"b\"]")
    and List.contains(lines(unsigned), "Signature: none")
}

expect List.all(["now 2026-13-01", "now 2026-02-29", "now 1969-12-31", "now 2026-12-15T24:00", "now 12:00", "now", "now 2026-12-15 extra", "decode", "decode a b", "verify x"], |command| !update(fixture, 1, command).ok and lines(update(fixture, 1, command)) == lines(fixture))
expect moment("2024-02-29T12:00:30Z") == Ok(1709208030)
expect moment("1970-01-01") == Ok(0)
expect date(253402300799) == "9999-12-31" and time(253402300799) == "23:59:59"

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect {
    failed = update(fixture, 1, "decode abc")
    restore(snapshot(failed)) == failed
}
expect restore(snapshot(update(init(0), 1, "now 2026-12-15"))) == update(init(0), 1, "now 2026-12-15")
expect restore("jwt-inspect 1\nnow unset\ntoken abc\nok 1\nmessage hi") == init(0)
