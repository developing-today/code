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

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 200, "Headers match without regard to case: ${header_names}. ${help}", { reset: init, example, apply })

## `kind` is 0 before any lookup, 1 for a status code, 2 for a header and 3
## for a list of one class of codes. `code` is the status code or the class
## digit; `header` is the header's canonical name and `value` its value.
Model : { kind : U64, code : U64, header : Str, value : Str, message : Str, ok : Bool }

title = "HTTP Status & Header Reference"
app_id = "http-status-ref"
help = "Try status 404, codes 4xx, header Cache-Control: max-age=60 or header Retry-After: 120."

init : U64 -> Model
init = |_seed| { kind: 0, code: 0, header: "", value: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["status", "404"])

refuse : Model, Str -> Model
refuse = |model, message| { ..model, ok: Bool.False, message }

## Messages depend only on the state, so a restored snapshot reads the same.
settle : Model -> Model
settle = |model| {
    message = match model.kind {
        1 => "Summaries follow RFC 9110 and the IANA status code registry."
        2 => "Header names are case-insensitive. Directives you omit keep their defaults."
        3 => "Enter status and a code for its retry and caching advice."
        _ => help
    }
    { ..model, ok: Bool.True, message }
}

apply : Model, List(Str) -> Model
apply = |model, words| {
    command = arg(words, 0)
    count = List.len(words)
    if command == "status" and count == 2 {
        code = three_digits(arg(words, 1))
        if code == 0 {
            refuse(model, "Enter a three-digit status code from 100 to 599, like 404.")
        } else {
            match find_status(code) {
                Ok(_) => settle({ ..model, kind: 1, code, header: "", value: "" })
                Err(_) => refuse(model, "${code.to_str()} is not a registered status code. ${class_hint(code)}")
            }
        }
    } else if command == "codes" and count == 2 {
        digit = class_digit(arg(words, 1))
        if digit == 0 { refuse(model, "Choose a class from 1xx to 5xx, like codes 4xx.") } else { settle({ ..model, kind: 3, code: digit, header: "", value: "" }) }
    } else if command == "header" and count >= 2 {
        name = without_colon(arg(words, 1))
        value = Str.join_with(List.drop_first(words, 2), " ")
        match find_header(name) {
            Ok(found) => settle({ ..model, kind: 2, code: 0, header: found.name, value })
            Err(_) => refuse(model, "That header is not in this reference. Try one of: ${header_names}.")
        }
    } else {
        refuse(model, help)
    }
}

## A status code as three ASCII digits from 100 to 599, or 0.
three_digits : Str -> U64
three_digits = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) != 3 or List.any(bytes, |b| b < 48 or b > 57) {
        0
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value < 100 or value > 599 { 0 } else { value }
    }
}

## "4xx", "4XX" or "4" for the client error class, or 0.
class_digit : Str -> U64
class_digit = |text| {
    bytes = Str.to_utf8(lower(text))
    first = List.first(bytes) ?? 0
    tail = List.drop_first(bytes, 1)
    if first < 49 or first > 53 or (tail != [] and tail != [120, 120]) { 0 } else { (first - 48).to_u64() }
}

lower : Str -> Str
lower = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

without_colon : Str -> Str
without_colon = |text| {
    bytes = Str.to_utf8(text)
    if List.last(bytes) == Ok(58) { Str.from_utf8_lossy(List.drop_last(bytes, 1)) } else { text }
}

class_name : U64 -> Str
class_name = |code| match code / 100 {
    1 => "informational"
    2 => "success"
    3 => "redirection"
    4 => "client error"
    _ => "server error"
}

class_hint : U64 -> Str
class_hint = |code| "Codes from ${(code / 100).to_str()}00 to ${(code / 100).to_str()}99 are ${class_name(code)} responses; enter codes ${(code / 100).to_str()}xx to list them."

Status : { code : U64, reason : Str, meaning : Str }

## The status codes registered with IANA that are in general use.
statuses : List(Status)
statuses = [
    { code: 100, reason: "Continue", meaning: "The server has the request headers; send the body." },
    { code: 101, reason: "Switching Protocols", meaning: "The connection is changing to the protocol named in Upgrade." },
    { code: 103, reason: "Early Hints", meaning: "Headers, usually Link preloads, sent before the final response." },
    { code: 200, reason: "OK", meaning: "The request succeeded and the body holds the result." },
    { code: 201, reason: "Created", meaning: "A new resource was made, usually at the URL in Location." },
    { code: 202, reason: "Accepted", meaning: "The request was queued but has not finished." },
    { code: 203, reason: "Non-Authoritative Information", meaning: "A proxy changed the origin's successful response." },
    { code: 204, reason: "No Content", meaning: "The request succeeded and there is no body." },
    { code: 205, reason: "Reset Content", meaning: "The request succeeded; clear the form that sent it." },
    { code: 206, reason: "Partial Content", meaning: "The body holds the byte ranges the Range header asked for." },
    { code: 207, reason: "Multi-Status", meaning: "WebDAV: the body reports a status for each resource." },
    { code: 300, reason: "Multiple Choices", meaning: "Several representations exist; the client picks one." },
    { code: 301, reason: "Moved Permanently", meaning: "The resource has a new permanent URL in Location." },
    { code: 302, reason: "Found", meaning: "The resource is temporarily at the URL in Location." },
    { code: 303, reason: "See Other", meaning: "Fetch the result with GET from the URL in Location." },
    { code: 304, reason: "Not Modified", meaning: "The cached copy is still current; the response has no body." },
    { code: 307, reason: "Temporary Redirect", meaning: "Repeat the same request at the URL in Location this time." },
    { code: 308, reason: "Permanent Redirect", meaning: "Repeat the same request at the URL in Location from now on." },
    { code: 400, reason: "Bad Request", meaning: "The server could not parse or accept the request." },
    { code: 401, reason: "Unauthorized", meaning: "The request needs valid credentials; see WWW-Authenticate." },
    { code: 402, reason: "Payment Required", meaning: "Reserved; some services use it when payment is due." },
    { code: 403, reason: "Forbidden", meaning: "The server understood the request and refuses it." },
    { code: 404, reason: "Not Found", meaning: "The server has no resource at this URL, or will not say." },
    { code: 405, reason: "Method Not Allowed", meaning: "The URL does not support this method; see Allow." },
    { code: 406, reason: "Not Acceptable", meaning: "No representation matches the request's Accept headers." },
    { code: 407, reason: "Proxy Authentication Required", meaning: "The proxy needs credentials; see Proxy-Authenticate." },
    { code: 408, reason: "Request Timeout", meaning: "The server gave up waiting for the whole request." },
    { code: 409, reason: "Conflict", meaning: "The request conflicts with the resource's current state." },
    { code: 410, reason: "Gone", meaning: "The resource was removed on purpose and will not return." },
    { code: 411, reason: "Length Required", meaning: "The server needs a Content-Length header." },
    { code: 412, reason: "Precondition Failed", meaning: "An If- header in the request did not hold." },
    { code: 413, reason: "Content Too Large", meaning: "The request body is larger than the server accepts." },
    { code: 414, reason: "URI Too Long", meaning: "The URL is longer than the server accepts." },
    { code: 415, reason: "Unsupported Media Type", meaning: "The server does not accept the body's Content-Type." },
    { code: 416, reason: "Range Not Satisfiable", meaning: "The requested byte range lies outside the resource." },
    { code: 417, reason: "Expectation Failed", meaning: "The server cannot meet the request's Expect header." },
    { code: 421, reason: "Misdirected Request", meaning: "This server cannot answer for the request's host." },
    { code: 422, reason: "Unprocessable Content", meaning: "The body parsed but its contents are invalid." },
    { code: 423, reason: "Locked", meaning: "WebDAV: the resource is locked." },
    { code: 424, reason: "Failed Dependency", meaning: "WebDAV: an earlier action this one needed failed." },
    { code: 425, reason: "Too Early", meaning: "The server will not process a request sent in TLS early data." },
    { code: 426, reason: "Upgrade Required", meaning: "Switch to the protocol named in Upgrade first." },
    { code: 428, reason: "Precondition Required", meaning: "The server needs a conditional request, such as If-Match." },
    { code: 429, reason: "Too Many Requests", meaning: "The client sent too many requests in a given time." },
    { code: 431, reason: "Request Header Fields Too Large", meaning: "One header, or all of them together, is too large." },
    { code: 451, reason: "Unavailable For Legal Reasons", meaning: "A legal demand blocks access to the resource." },
    { code: 500, reason: "Internal Server Error", meaning: "The server failed in a way it did not expect." },
    { code: 501, reason: "Not Implemented", meaning: "The server does not support this method at all." },
    { code: 502, reason: "Bad Gateway", meaning: "A gateway or proxy got an invalid response upstream." },
    { code: 503, reason: "Service Unavailable", meaning: "The server is overloaded or down for maintenance." },
    { code: 504, reason: "Gateway Timeout", meaning: "A gateway or proxy got no response upstream in time." },
    { code: 505, reason: "HTTP Version Not Supported", meaning: "The server does not support the request's HTTP version." },
    { code: 507, reason: "Insufficient Storage", meaning: "WebDAV: the server has no room to finish the request." },
    { code: 508, reason: "Loop Detected", meaning: "WebDAV: the server found an infinite loop." },
    { code: 511, reason: "Network Authentication Required", meaning: "A captive portal wants a sign-in before network access." },
]

find_status : U64 -> Try(Status, [NotFound])
find_status = |code| List.find_first(statuses, |s| s.code == code)

## What a client should do about retrying, for each code.
retry : U64 -> Str
retry = |code| match code {
    100 => "send the body, then wait for the final response"
    103 => "wait for the final response"
    101 => "continue on the new protocol"
    304 => "reuse the cached copy"
    300 => "choose a representation"
    401 => "retry with valid credentials"
    407 => "retry with proxy credentials"
    408 => "retrying is safe if the request is idempotent"
    409 => "retry after fetching the current state"
    412 => "retry after fetching the current version"
    413 => "retry with a smaller body"
    414 => "retry with a shorter URL"
    421 => "retry on a new connection"
    425 => "retry after the TLS handshake completes"
    426 => "retry after upgrading the protocol"
    428 => "retry with a conditional header"
    429 => "retry after the Retry-After delay"
    431 => "retry with smaller headers"
    501 => "retrying unchanged is pointless"
    503 => "retry after the Retry-After delay"
    505 => "retry with a supported HTTP version"
    511 => "sign in to the network, then retry"
    _ => match code / 100 {
        2 => "nothing to retry"
        3 => "follow the URL in Location"
        4 => "retrying unchanged is pointless"
        _ => "retry with backoff if the request is idempotent"
    }
}

## RFC 9110 section 15.1: codes caches may reuse with a heuristic lifetime.
heuristic : List(U64)
heuristic = [200, 203, 204, 206, 300, 301, 308, 404, 405, 410, 414, 501]

caching : U64 -> Str
caching = |code| {
    if List.contains(heuristic, code) {
        "Caching: cacheable by default; without Cache-Control or Expires a cache may pick a heuristic lifetime."
    } else if code < 200 {
        "Caching: never stored; it is not a final response."
    } else {
        "Caching: stored only when Cache-Control or Expires says so."
    }
}

Header : { name : Str, meaning : Str }

headers : List(Header)
headers = [
    { name: "Cache-Control", meaning: "Directives for how long and where caches may keep the response." },
    { name: "Retry-After", meaning: "How long to wait before the next request, after a 503 or 429 or a redirect." },
    { name: "ETag", meaning: "An opaque version tag; send it back in If-None-Match or If-Match." },
    { name: "Last-Modified", meaning: "When the resource last changed; send it back in If-Modified-Since." },
    { name: "If-None-Match", meaning: "Ask for the body only if no listed ETag matches; a match yields 304." },
    { name: "If-Modified-Since", meaning: "Ask for the body only if it changed after this date; otherwise 304." },
    { name: "Expires", meaning: "The date after which the response is stale; Cache-Control max-age wins over it." },
    { name: "Age", meaning: "Seconds the response has spent in caches since the origin made it." },
    { name: "Vary", meaning: "Request headers whose values select different cached responses." },
    { name: "Location", meaning: "The URL to follow after a redirect, or of a resource a 201 created." },
    { name: "Content-Type", meaning: "The media type of the body, such as text/html; charset=utf-8." },
    { name: "Content-Length", meaning: "The size of the body in bytes." },
    { name: "Content-Encoding", meaning: "Codings applied to the body, such as gzip or br; decode before use." },
    { name: "Allow", meaning: "The methods the URL supports; sent with 405." },
    { name: "WWW-Authenticate", meaning: "How to authenticate; sent with 401." },
    { name: "Authorization", meaning: "Credentials for the server, such as Bearer or Basic." },
    { name: "Set-Cookie", meaning: "Stores a cookie in the client; a response with it is often not shared." },
]

header_names : Str
header_names = Str.join_with(List.map(headers, |h| h.name), ", ")

find_header : Str -> Try(Header, [NotFound])
find_header = |name| List.find_first(headers, |h| lower(h.name) == lower(name))

## A whole number of seconds from one to ten digits, or an error.
seconds : Str -> Try(U64, [Invalid])
seconds = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 10 or List.any(bytes, |b| b < 48 or b > 57) {
        Err(Invalid)
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

## 90061 reads 1d 1h 1m 1s.
span : U64 -> Str
span = |total| {
    parts = [
        { count: total / 86400, unit: "d" },
        { count: total % 86400 / 3600, unit: "h" },
        { count: total % 3600 / 60, unit: "m" },
        { count: total % 60, unit: "s" },
    ]
    kept = List.keep_if(parts, |part| part.count > 0)
    if List.is_empty(kept) { "0s" } else { Str.join_with(List.map(kept, |part| "${part.count.to_str()}${part.unit}"), " ") }
}

## A lifetime as "a 60-second", with the span when it is a minute or more.
lifetime : U64 -> Str
lifetime = |n| if n < 60 { "a ${n.to_str()}-second" } else { "a ${n.to_str()}-second (${span(n)})" }

directive : Str -> Str
directive = |raw| {
    text = Str.trim(raw)
    parts = Str.split_on(text, "=")
    name = lower(Str.trim(List.first(parts) ?? ""))
    value = Str.trim(Str.join_with(List.drop_first(parts, 1), "="))
    number = seconds(value)
    timed = |what| match number {
        Ok(n) => "${text}: ${what(n)}"
        Err(_) => "${text}: ${name} needs a whole number of seconds"
    }
    match name {
        "max-age" => timed(|n| if n == 0 { "stale at once, so every reuse needs revalidation" } else { "${lifetime(n)} freshness lifetime" })
        "s-maxage" => timed(|n| "${lifetime(n)} freshness lifetime in shared caches, overriding max-age there")
        "stale-while-revalidate" => timed(|n| "may be served stale for ${n.to_str()} more seconds while a cache revalidates it")
        "stale-if-error" => timed(|n| "may be served stale for ${n.to_str()} more seconds if the origin fails")
        "no-store" => "${text}: no cache may store the response"
        "no-cache" => "${text}: caches may store it but must revalidate before each reuse"
        "private" => "${text}: only the user's own cache may store it"
        "public" => "${text}: shared caches may store it, even for authenticated requests"
        "must-revalidate" => "${text}: once stale, it must be revalidated before reuse"
        "proxy-revalidate" => "${text}: once stale, shared caches must revalidate it before reuse"
        "immutable" => "${text}: it will not change while fresh, so skip revalidation"
        "no-transform" => "${text}: intermediaries must not change the body"
        "must-understand" => "${text}: store it only if the cache understands the status code"
        _ => "${text}: not a standard directive; caches ignore it"
    }
}

value_lines : Str, Str -> List(Str)
value_lines = |name, value| {
    if value == "" {
        []
    } else if name == "Cache-Control" {
        List.map(List.keep_if(Str.split_on(value, ","), |d| Str.trim(d) != ""), directive)
    } else if name == "Retry-After" {
        match seconds(value) {
            Ok(n) => ["${value}: wait ${n.to_str()} seconds (${span(n)}) before retrying"]
            Err(_) => ["${value}: read as an HTTP date; wait until then"]
        }
    } else if name == "Age" {
        match seconds(value) {
            Ok(n) => ["${value}: cached for ${n.to_str()} seconds so far"]
            Err(_) => ["${value}: Age must be a whole number of seconds"]
        }
    } else if name == "Content-Length" {
        match seconds(value) {
            Ok(n) => ["${value}: the body is ${n.to_str()} bytes"]
            Err(_) => ["${value}: Content-Length must be a whole number of bytes"]
        }
    } else {
        ["Value: ${value}"]
    }
}

lines : Model -> List(Str)
lines = |model| match model.kind {
    1 => status_lines(model.code)
    2 => header_lines(model.header, model.value)
    3 => List.map(List.keep_if(statuses, |s| s.code / 100 == model.code), |s| "${s.code.to_str()} ${s.reason}")
    _ => []
}

status_lines : U64 -> List(Str)
status_lines = |code| match find_status(code) {
    Ok(s) => [
        "${code.to_str()} ${s.reason}, ${class_name(code)}, ${retry(code)}",
        "Meaning: ${s.meaning}",
        caching(code),
        "Example: HTTP/1.1 ${code.to_str()} ${s.reason}",
    ]
    Err(_) => []
}

header_lines : Str, Str -> List(Str)
header_lines = |name, value| match find_header(name) {
    Ok(h) => List.concat([if value == "" { h.name } else { "${h.name}: ${value}" }, "Meaning: ${h.meaning}"], value_lines(h.name, value))
    Err(_) => []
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
snapshot_body = |m| match m.kind {
    1 => "status ${m.code.to_str()}"
    2 => if m.value == "" { "header ${m.header}" } else { "header ${m.header}: ${m.value}" }
    3 => "codes ${m.code.to_str()}xx"
    _ => ""
}

restore_body : Str -> Model
restore_body = |text| {
    known = Str.starts_with(text, "status ") or Str.starts_with(text, "header ") or Str.starts_with(text, "codes ")
    restored = update(init(0), 1, text)
    if known and restored.ok { restored } else { init(0) }
}

## Oracles from RFC 9110: 404 is a client error that will not change on a
## plain retry, 503 and 429 point at Retry-After, max-age=60 is 60 seconds
## of freshness, and section 15.1 lists the heuristically cacheable codes.
expect List.first(lines(example(init(0)))) == Ok("404 Not Found, client error, retrying unchanged is pointless")
expect lines(example(init(0))) == ["404 Not Found, client error, retrying unchanged is pointless", "Meaning: The server has no resource at this URL, or will not say.", "Caching: cacheable by default; without Cache-Control or Expires a cache may pick a heuristic lifetime.", "Example: HTTP/1.1 404 Not Found"]
expect lines(update(init(0), 1, "header Cache-Control: max-age=60")) == ["Cache-Control: max-age=60", "Meaning: Directives for how long and where caches may keep the response.", "max-age=60: a 60-second (1m) freshness lifetime"]
expect List.drop_first(lines(update(init(0), 1, "header cache-control max-age=30, no-cache, s-maxage=3600, x-mine")), 2) == ["max-age=30: a 30-second freshness lifetime", "no-cache: caches may store it but must revalidate before each reuse", "s-maxage=3600: a 3600-second (1h) freshness lifetime in shared caches, overriding max-age there", "x-mine: not a standard directive; caches ignore it"]
expect List.last(lines(update(init(0), 1, "header Cache-Control: max-age=soon"))) == Ok("max-age=soon: max-age needs a whole number of seconds")
expect List.last(lines(update(init(0), 1, "header Cache-Control: max-age=0"))) == Ok("max-age=0: stale at once, so every reuse needs revalidation")
expect List.last(lines(update(init(0), 1, "header Retry-After: 120"))) == Ok("120: wait 120 seconds (2m) before retrying")
expect List.last(lines(update(init(0), 1, "header Age: 30"))) == Ok("30: cached for 30 seconds so far")
expect List.last(lines(update(init(0), 1, "header Retry-After: Wed, 21 Oct 2026 07:28:00 GMT"))) == Ok("Wed, 21 Oct 2026 07:28:00 GMT: read as an HTTP date; wait until then")
expect List.last(lines(update(init(0), 1, "header content-length: 1024"))) == Ok("1024: the body is 1024 bytes")
expect lines(update(init(0), 1, "header ETag")) == ["ETag", "Meaning: An opaque version tag; send it back in If-None-Match or If-Match."]
expect List.first(lines(update(init(0), 1, "status 503"))) == Ok("503 Service Unavailable, server error, retry after the Retry-After delay")
expect List.first(lines(update(init(0), 1, "status 429"))) == Ok("429 Too Many Requests, client error, retry after the Retry-After delay")
expect List.first(lines(update(init(0), 1, "status 502"))) == Ok("502 Bad Gateway, server error, retry with backoff if the request is idempotent")
expect List.first(lines(update(init(0), 1, "status 200"))) == Ok("200 OK, success, nothing to retry")
expect List.first(lines(update(init(0), 1, "status 301"))) == Ok("301 Moved Permanently, redirection, follow the URL in Location")
expect List.first(lines(update(init(0), 1, "status 100"))) == Ok("100 Continue, informational, send the body, then wait for the final response")
expect List.get(lines(update(init(0), 1, "status 500")), 2) == Ok("Caching: stored only when Cache-Control or Expires says so.")
expect List.get(lines(update(init(0), 1, "status 101")), 2) == Ok("Caching: never stored; it is not a final response.")
expect lines(update(init(0), 1, "codes 1xx")) == ["100 Continue", "101 Switching Protocols", "103 Early Hints"]
expect lines(update(init(0), 1, "codes 3")) == lines(update(init(0), 1, "codes 3XX"))
expect List.len(lines(update(init(0), 1, "codes 5xx"))) == 9
expect List.all(statuses, |s| s.code >= 100 and s.code <= 599 and List.len(status_lines(s.code)) == 4)
expect List.all(heuristic, |code| find_status(code) != Err(NotFound))
expect span(90061) == "1d 1h 1m 1s" and span(0) == "0s" and span(3600) == "1h"
# Errors keep the previous result and say what to fix.
expect update(init(0), 1, "status 418").message == "418 is not a registered status code. Codes from 400 to 499 are client error responses; enter codes 4xx to list them."
expect !update(init(0), 1, "status 600").ok
expect !update(init(0), 1, "status 99").ok
expect !update(init(0), 1, "status 4o4").ok
expect !update(init(0), 1, "status").ok
expect !update(init(0), 1, "codes 6xx").ok
expect !update(init(0), 1, "codes 4x").ok
expect !update(init(0), 1, "header X-Unknown: 1").ok
expect !update(init(0), 1, "lookup 404").ok
expect lines(update(example(init(0)), 1, "status 999")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "status 404"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect snapshot_body(update(init(0), 1, "header cache-control: max-age=60")) == "header Cache-Control: max-age=60"
expect restore_body("header Cache-Control: max-age=60") == update(init(0), 1, "header cache-control: max-age=60")
expect restore_body(snapshot_body(update(init(0), 1, "codes 4"))) == update(init(0), 1, "codes 4xx")
expect restore_body(snapshot_body(update(init(0), 1, "header ETag"))) == update(init(0), 1, "header ETag")
expect restore_body("") == init(0) and snapshot_body(init(0)) == "" and restore_body("status 999") == init(0) and restore_body("help") == init(0)
expect view(restore_body(snapshot_body(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "HTTP Status & Header Reference") and Str.contains(records(example(init(0))), "404 Not Found")
expect Str.contains(stdio_view(update(init(0), 1, "header Cache-Control: max-age=60")), "a 60-second (1m) freshness lifetime")
