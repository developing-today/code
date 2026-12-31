import kit.Commands
import kit.Panel
import primitives.OptionalCap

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

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    data = panel(model)
    row = hs_buttons(model)
    rendered = Panel.with_lines(data, List.keep_if(data.lines, |line| line != row))
    actions = List.map(hs_button_labels(model), |label| {
        command = lower(label)
        { id: command, action: command, label }
    })
    Panel.render(rendered, actions)
}

stdio_view : Model -> Str
stdio_view = |model| "${Panel.text(panel(model))}\n${hs_buttons(model)}"

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    dispatch = |m| Commands.dispatch(m, raw, 200, "Headers match without regard to case: ${header_names}. ${help} Challenge: play starts a status-code quiz; answer 1-4 (or bare 1-4), hint (30 points), next, quit. Answers are final.", { reset: init, example, apply })
    words = List.keep_if(Str.split_on(lower(Str.trim(raw)), " "), |w| w != "")
    command = hs_unbracket(List.first(words) ?? "")
    count = List.len(words)
    utility = command == "status" or command == "codes" or command == "header" or command == "example"
    single = command == "play" or command == "next" or command == "hint" or command == "undo" or command == "quit" or command == "example" or command == "help" or command == "reset" or command == "1" or command == "2" or command == "3" or command == "4"
    if List.len(Str.to_utf8(raw)) > 200 or Str.contains(raw, "\n") {
        dispatch(model)
    } else if command == "hsq1" {
        Commands.fail(model, "Snapshot text is not a command and cannot be played; type play to start a challenge.")
    } else if words == ["try", "an", "example"] {
        if model.game_state == 1 {
            Commands.fail(model, "No lookups mid-challenge: answer, hint, or quit first.")
        } else {
            example(if model.game_state > 1 { hs_clear_game(model) } else { model })
        }
    } else if single and count != 1 {
        Commands.fail(model, "\"${command}\" takes no extra words; type it on its own.")
    } else if command == "play" {
        if model.game_state == 1 {
            Commands.fail(model, "A challenge is already running; play would wipe its score and lives. Answer, or quit first.")
        } else {
            hs_start(model, 0)
        }
    } else if command == "next" {
        hs_next(model)
    } else if command == "hint" {
        hs_hint(model)
    } else if command == "undo" {
        hs_undo(model)
    } else if command == "quit" {
        hs_quit(model)
    } else if command == "help" {
        if model.game_state == 1 {
            { ..model, ok: Bool.True, message: "Goal: finish 6 rounds with 5+ correct before 3 wrong answers spend your lives. Answer 1-4; hint costs 30 points; answers are final; quit leaves the challenge." }
        } else {
            { ..model, ok: Bool.True, message: "Headers match without regard to case: ${header_names}. ${help} Challenge: play starts a status-code quiz; answer 1-4 (or bare 1-4), hint (30 points), next, quit. Answers are final." }
        }
    } else if command == "reset" {
        if model.game_state == 1 {
            Commands.fail(model, "Reset would wipe the running challenge; quit first if you really want to abandon it.")
        } else {
            init(0)
        }
    } else if command == "answer" and count != 2 {
        Commands.fail(model, "Use answer <1-4> with no extra words, like answer 2.")
    } else if command == "answer" {
        hs_answer(model, hs_answer_number(words))
    } else if command == "1" or command == "2" or command == "3" or command == "4" {
        hs_answer(model, hs_digit(command))
    } else if model.game_state == 1 and utility {
        Commands.fail(model, "No lookups mid-challenge: answer, hint, or quit first.")
    } else if command == "example" {
        example(if model.game_state > 1 { hs_clear_game(model) } else { model })
    } else if command == "status" or command == "codes" or command == "header" {
        apply(if model.game_state > 1 { hs_clear_game(model) } else { model }, hs_command_words(raw, command))
    } else {
        dispatch(model)
    }
}

## A button label typed with its brackets, like "[Play]" or "[2]", means
## the same as the bare label.
hs_unbracket : Str -> Str
hs_unbracket = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) >= 3 and List.first(bytes) == Ok(91) and List.last(bytes) == Ok(93) {
        Str.from_utf8_lossy(List.drop_last(List.drop_first(bytes, 1), 1))
    } else {
        text
    }
}

## The typed words with the command word normalized (lowercase, brackets
## stripped) and argument case preserved for header values.
hs_command_words : Str, Str -> List(Str)
hs_command_words = |raw, command| {
    typed = List.keep_if(Str.split_on(Str.trim(raw), " "), |w| w != "")
    List.concat([command], List.drop_first(typed, 1))
}

## `kind` is 0 before any lookup, 1 for a status code, 2 for a header and 3
## for a list of one class of codes. `code` is the status code or the class
## digit; `header` is the header's canonical name and `value` its value.
## Challenge fields are all zero/false while no quiz runs. `game_state` is
## 0 off, 1 playing, 2 won, 3 lost; `game_round` counts answers given in
## the current campaign (0-6). The `game_prev_*` fields hold the state
## before the last answer, kept for snapshot compatibility; undo is off.
Model : {
    kind : U64,
    code : U64,
    header : Str,
    value : Str,
    message : Str,
    ok : Bool,
    game_state : U64,
    game_campaign : U64,
    game_round : U64,
    game_score : U64,
    game_lives : U64,
    game_streak : U64,
    game_correct : U64,
    game_hints : U64,
    game_hint : Bool,
    game_can_undo : Bool,
    game_prev_state : U64,
    game_prev_round : U64,
    game_prev_score : U64,
    game_prev_lives : U64,
    game_prev_streak : U64,
    game_prev_correct : U64,
    game_prev_hints : U64,
    game_prev_hint : Bool,
    game_prev_message : Str,
}

title = "HTTP Status & Header Reference"
app_id = "http-status-ref"
help = "Try status 404, codes 4xx, header Cache-Control: max-age=60 or header Retry-After: 120."

init : U64 -> Model
init = |_seed| {
    kind: 0,
    code: 0,
    header: "",
    value: "",
    message: help,
    ok: Bool.True,
    game_state: 0,
    game_campaign: 0,
    game_round: 0,
    game_score: 0,
    game_lives: 0,
    game_streak: 0,
    game_correct: 0,
    game_hints: 0,
    game_hint: Bool.False,
    game_can_undo: Bool.False,
    game_prev_state: 0,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_lives: 0,
    game_prev_streak: 0,
    game_prev_correct: 0,
    game_prev_hints: 0,
    game_prev_hint: Bool.False,
    game_prev_message: "",
}

example : Model -> Model
example = |model| apply(model, ["status", "404"])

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
    command = Commands.arg(words, 0)
    count = List.len(words)
    if command == "status" and count == 2 {
        code = three_digits(Commands.arg(words, 1))
        if code == 0 {
            Commands.fail(model, "Enter a three-digit status code from 100 to 599, like 404.")
        } else {
            match find_status(code) {
                Ok(_) => settle({ ..model, kind: 1, code, header: "", value: "" })
                Err(_) => Commands.fail(model, "${code.to_str()} is not a registered status code. ${class_hint(code)}")
            }
        }
    } else if command == "codes" and count == 2 {
        digit = class_digit(Commands.arg(words, 1))
        if digit == 0 { Commands.fail(model, "Choose a class from 1xx to 5xx, like codes 4xx.") } else { settle({ ..model, kind: 3, code: digit, header: "", value: "" }) }
    } else if command == "header" and count >= 2 {
        name = without_colon(Commands.arg(words, 1))
        value = Str.join_with(List.drop_first(words, 2), " ")
        match find_header(name) {
            Ok(found) => settle({ ..model, kind: 2, code: 0, header: found.name, value })
            Err(_) => Commands.fail(model, "That header is not in this reference. Try one of: ${header_names}.")
        }
    } else if command == "status" {
        Commands.fail(model, "Use status <code> with exactly one code, like status 404.")
    } else if command == "codes" {
        Commands.fail(model, "Use codes <class> with exactly one class, like codes 4xx.")
    } else if command == "header" {
        Commands.fail(model, "Use header <name> or header <name>: <value>, like header ETag.")
    } else {
        Commands.fail(model, help)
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
lines = |model| if model.game_state != 0 {
    hs_game_lines(model)
} else {
    match model.kind {
        1 => status_lines(model.code)
        2 => header_lines(model.header, model.value)
        3 => List.map(List.keep_if(statuses, |s| s.code / 100 == model.code), |s| "${s.code.to_str()} ${s.reason}")
        _ => []
    }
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

## With no challenge state the snapshot is the legacy canonical command
## form. Challenge snapshots ("hsq1 ...") carry the numeric game fields in
## the space-separated head, then a length-prefixed payload of message,
## previous message and the legacy utility snapshot, so arbitrary message
## or header text round-trips exactly.
snapshot : Model -> Str
snapshot = |m| if hs_game_default(m) {
    hs_utility_snapshot(m)
} else {
    head = Str.join_with(
        List.map(
            [
                m.game_state,
                m.game_campaign,
                m.game_round,
                m.game_score,
                m.game_lives,
                m.game_streak,
                m.game_correct,
                m.game_hints,
                hs_bool_num(m.game_hint),
                hs_bool_num(m.game_can_undo),
                m.game_prev_state,
                m.game_prev_round,
                m.game_prev_score,
                m.game_prev_lives,
                m.game_prev_streak,
                m.game_prev_correct,
                m.game_prev_hints,
                hs_bool_num(m.game_prev_hint),
                hs_bool_num(m.ok),
                List.len(Str.to_utf8(m.message)),
                List.len(Str.to_utf8(m.game_prev_message)),
            ],
            |n| n.to_str(),
        ),
        " ",
    )
    "hsq1 ${head}|${m.message}${m.game_prev_message}${hs_utility_snapshot(m)}"
}

hs_utility_snapshot : Model -> Str
hs_utility_snapshot = |m| match m.kind {
    1 => "status ${m.code.to_str()}"
    2 => if m.value == "" { "header ${m.header}" } else { "header ${m.header}: ${m.value}" }
    3 => "codes ${m.code.to_str()}xx"
    _ => ""
}

hs_game_default : Model -> Bool
hs_game_default = |m|
    m.game_state == 0 and
    m.game_campaign == 0 and
    m.game_round == 0 and
    m.game_score == 0 and
    m.game_lives == 0 and
    m.game_streak == 0 and
    m.game_correct == 0 and
    m.game_hints == 0 and
    !m.game_hint and
    !m.game_can_undo and
    m.game_prev_state == 0 and
    m.game_prev_round == 0 and
    m.game_prev_score == 0 and
    m.game_prev_lives == 0 and
    m.game_prev_streak == 0 and
    m.game_prev_correct == 0 and
    m.game_prev_hints == 0 and
    !m.game_prev_hint and
    m.game_prev_message == ""

hs_bool_num : Bool -> U64
hs_bool_num = |b| if b { 1 } else { 0 }

restore : Str -> Model
restore = |text| if Str.starts_with(text, "hsq1 ") {
    hs_restore_game(text)
} else {
    known = Str.starts_with(text, "status ") or Str.starts_with(text, "header ") or Str.starts_with(text, "codes ")
    restored = update(init(0), 1, text)
    if known and restored.ok { restored } else { init(0) }
}

hs_num : List(Str), U64 -> U64
hs_num = |tokens, index| match seconds(List.get(tokens, index) ?? "x") {
    Ok(n) => n
    Err(_) => 0
}

hs_restore_game : Str -> Model
hs_restore_game = |text| {
    parts = Str.split_on(text, "|")
    tokens = Str.split_on(List.first(parts) ?? "", " ")
    payload = Str.to_utf8(Str.join_with(List.drop_first(parts, 1), "|"))
    message_len = hs_num(tokens, 20)
    prev_len = hs_num(tokens, 21)
    message = Str.from_utf8_lossy(List.take_first(payload, message_len))
    prev_message = Str.from_utf8_lossy(List.take_first(List.drop_first(payload, message_len), prev_len))
    utility = Str.from_utf8_lossy(List.drop_first(payload, message_len + prev_len))
    base = if utility == "" { init(0) } else { update(init(0), 1, utility) }
    if List.len(tokens) != 22 or List.len(payload) < message_len + prev_len or (utility != "" and !base.ok) or !hs_snapshot_ok(tokens) {
        init(0)
    } else {
        {
            ..base,
            message,
            ok: hs_num(tokens, 19) == 1,
            game_state: hs_num(tokens, 1),
            game_campaign: hs_num(tokens, 2),
            game_round: hs_num(tokens, 3),
            game_score: hs_num(tokens, 4),
            game_lives: hs_num(tokens, 5),
            game_streak: hs_num(tokens, 6),
            game_correct: hs_num(tokens, 7),
            game_hints: hs_num(tokens, 8),
            game_hint: hs_num(tokens, 9) == 1,
            game_can_undo: hs_num(tokens, 10) == 1,
            game_prev_state: hs_num(tokens, 11),
            game_prev_round: hs_num(tokens, 12),
            game_prev_score: hs_num(tokens, 13),
            game_prev_lives: hs_num(tokens, 14),
            game_prev_streak: hs_num(tokens, 15),
            game_prev_correct: hs_num(tokens, 16),
            game_prev_hints: hs_num(tokens, 17),
            game_prev_hint: hs_num(tokens, 18) == 1,
            game_prev_message: prev_message,
        }
    }
}

## A restored challenge must be a state play can actually reach: bounded
## fields, lives/correct/round in agreement, a score the answers and hints
## could have produced, and a previous-answer record that matches. Anything
## else (forged wins, inflated scores, impossible lives) restores as init.
## Subtractions are guarded so tampered fields cannot underflow U64.
hs_snapshot_ok : List(Str) -> Bool
hs_snapshot_ok = |tokens| {
    state = hs_num(tokens, 1)
    campaign = hs_num(tokens, 2)
    round = hs_num(tokens, 3)
    score = hs_num(tokens, 4)
    lives = hs_num(tokens, 5)
    streak = hs_num(tokens, 6)
    correct = hs_num(tokens, 7)
    hints = hs_num(tokens, 8)
    hint = hs_num(tokens, 9)
    can_undo = hs_num(tokens, 10)
    prev_state = hs_num(tokens, 11)
    prev_round = hs_num(tokens, 12)
    prev_score = hs_num(tokens, 13)
    prev_lives = hs_num(tokens, 14)
    prev_streak = hs_num(tokens, 15)
    prev_correct = hs_num(tokens, 16)
    prev_hints = hs_num(tokens, 17)
    prev_hint = hs_num(tokens, 18)
    ok_flag = hs_num(tokens, 19)
    tier = if campaign > 2 { 2 } else { campaign }
    wrong = if round >= correct { round - correct } else { 999 }
    prev_wrong = if prev_round >= prev_correct { prev_round - prev_correct } else { 999 }
    expected_lives = if wrong <= 3 { 3 - wrong } else { 999 }
    prev_expected_lives = if prev_wrong <= 3 { 3 - prev_wrong } else { 999 }
    earned = correct * (100 + 20 * tier)
    min_score = if earned >= 30 * hints { earned - 30 * hints } else { 0 }
    prev_earned = prev_correct * (100 + 20 * tier)
    prev_min_score = if prev_earned >= 30 * prev_hints { prev_earned - 30 * prev_hints } else { 0 }
    basic = state >= 1 and state <= 3 and campaign <= 9999 and round <= 6 and score <= 900 + 120 * tier and score >= min_score and lives <= 3 and streak <= correct and correct <= round and hints <= 6 and hint <= 1 and can_undo <= 1 and prev_state <= 1 and prev_round <= 6 and prev_score <= 900 + 120 * tier and prev_score >= prev_min_score and prev_lives <= 3 and prev_streak <= prev_correct and prev_correct <= prev_round and prev_hints <= 6 and prev_hint <= 1 and ok_flag <= 1
    playing = state != 1 or (round < 6 and lives >= 1 and wrong < 3 and lives == expected_lives and hints <= round + 1 and (hint == 0 or hints >= 1))
    won = state != 2 or (round == 6 and correct >= 5 and wrong <= 1 and lives == expected_lives and hint == 0)
    lost = state != 3 or (hint == 0 and ((lives == 0 and wrong == 3 and round >= 3) or (round == 6 and correct < 5 and wrong <= 2 and lives == expected_lives)))
    previous = (can_undo == 0 or (prev_state == 1 and round == prev_round + 1)) and (prev_state == 0 or (prev_round < 6 and prev_lives >= 1 and prev_wrong < 3 and prev_lives == prev_expected_lives))
    basic and playing and won and lost and previous
}

## ---- Challenge mode -------------------------------------------------------
## A deterministic status-code quiz over the reference table above: three
## campaigns of six rounds, each harder than the last. Three lives; a
## campaign is won by finishing all six rounds with at least five correct.
## Correct answers score 100 plus round, campaign and streak bonuses; a
## hint costs 30 points and is refused until the score can pay it.
## Answers are final (no undo). Utility lookups are refused
## mid-challenge so the reference cannot be used to cheat; after a win or
## loss a lookup clears the finished challenge and answers normally.

## State-appropriate buttons; every label dispatches exactly as typed.
## Hint is only offered when it can actually be paid for.
hs_button_labels : Model -> List(Str)
hs_button_labels = |model| if model.game_state == 1 {
    if model.game_score >= 30 and !model.game_hint {
        ["1", "2", "3", "4", "Hint", "Quit"]
    } else {
        ["1", "2", "3", "4", "Quit"]
    }
} else if model.game_state > 1 {
    ["Next", "Play", "Quit", "Example"]
} else {
    ["Play", "Example", "Help"]
}

hs_buttons : Model -> Str
hs_buttons = |model| {
    names = Str.join_with(List.map(hs_button_labels(model), |label| "[${label}]"), " ")
    "Buttons: ${names}"
}

HsQuestion : { q : Str, options : List(Str), answer : U64, hint : Str, explain : Str }

hs_questions : List(HsQuestion)
hs_questions = [
    # Campaign 1: classes and everyday codes.
    { q: "404 belongs to which class?", options: ["success", "redirection", "client error", "server error"], answer: 3, hint: "The first digit names the class; 4 is the client.", explain: "4xx is client error; 5xx is server error." },
    { q: "A POST created a new resource. Which code?", options: ["200 OK", "201 Created", "204 No Content", "301 Moved Permanently"], answer: 2, hint: "Location usually holds the new URL.", explain: "201 Created, usually with Location for the new resource." },
    { q: "301 Moved Permanently means what?", options: ["try Location this once", "the resource has a new permanent URL", "your cached copy is current", "success with no body"], answer: 2, hint: "Permanent, unlike 302 Found.", explain: "301 points at the new permanent URL in Location." },
    { q: "The client sent too many requests. Which code?", options: ["408 Request Timeout", "429 Too Many Requests", "503 Service Unavailable", "413 Content Too Large"], answer: 2, hint: "It pairs with Retry-After, like 503 does.", explain: "429 Too Many Requests; wait for Retry-After." },
    { q: "Which code says retry after the Retry-After delay?", options: ["404 Not Found", "403 Forbidden", "503 Service Unavailable", "410 Gone"], answer: 3, hint: "Overload or maintenance on the server side.", explain: "503 (and 429) point at Retry-After." },
    { q: "Which is cacheable by default (heuristic lifetime)?", options: ["500 Internal Server Error", "404 Not Found", "401 Unauthorized", "302 Found"], answer: 2, hint: "RFC 9110 section 15.1 lists some 4xx codes too.", explain: "404 is heuristically cacheable; 500, 401 and 302 are not." },
    # Campaign 2: easily confused pairs.
    { q: "Logged in, but the server still refuses and re-login will not help. Which code?", options: ["401 Unauthorized", "403 Forbidden", "407 Proxy Authentication Required", "451 Unavailable For Legal Reasons"], answer: 2, hint: "401 asks for credentials; this one is a flat refusal.", explain: "403 Forbidden: understood, and refused." },
    { q: "Permanent redirect that must keep the request method. Which code?", options: ["301 Moved Permanently", "302 Found", "307 Temporary Redirect", "308 Permanent Redirect"], answer: 4, hint: "307 keeps the method but is temporary.", explain: "308 is permanent and repeats the same request." },
    { q: "304 Not Modified tells the client what?", options: ["follow Location", "the cached copy is still current; no body", "retry with credentials", "the resource is gone for good"], answer: 2, hint: "It answers If-None-Match or If-Modified-Since.", explain: "304 means reuse the cached copy." },
    { q: "The body parsed fine but its contents are invalid. Which code?", options: ["400 Bad Request", "409 Conflict", "422 Unprocessable Content", "415 Unsupported Media Type"], answer: 3, hint: "400 is for requests the server cannot parse or accept.", explain: "422: parsed, but semantically invalid." },
    { q: "A gateway got an invalid response from upstream. Which code?", options: ["500 Internal Server Error", "502 Bad Gateway", "503 Service Unavailable", "504 Gateway Timeout"], answer: 2, hint: "504 is when upstream does not answer in time.", explain: "502 Bad Gateway: invalid upstream response." },
    { q: "Which is NOT cacheable by default?", options: ["200 OK", "301 Moved Permanently", "404 Not Found", "500 Internal Server Error"], answer: 4, hint: "Three of these are on the RFC 9110 heuristic list.", explain: "500 is stored only when Cache-Control or Expires says so." },
    # Campaign 3: the obscure corners.
    { q: "The server will not process a request sent in TLS early data. Which code?", options: ["408 Request Timeout", "425 Too Early", "428 Precondition Required", "421 Misdirected Request"], answer: 2, hint: "Retry after the TLS handshake completes.", explain: "425 Too Early guards against replayed early data." },
    { q: "This server cannot answer for the request's host. Which code?", options: ["421 Misdirected Request", "404 Not Found", "502 Bad Gateway", "400 Bad Request"], answer: 1, hint: "Retry on a new connection.", explain: "421 Misdirected Request: wrong server for that host." },
    { q: "A legal demand blocks access to the resource. Which code?", options: ["403 Forbidden", "451 Unavailable For Legal Reasons", "410 Gone", "511 Network Authentication Required"], answer: 2, hint: "The number nods to a famous novel about burning books.", explain: "451 is for legal blocks, not ordinary refusals." },
    { q: "A captive portal wants a sign-in before network access. Which code?", options: ["401 Unauthorized", "407 Proxy Authentication Required", "511 Network Authentication Required", "403 Forbidden"], answer: 3, hint: "401 is the origin, 407 is a proxy; this is the network.", explain: "511 is the captive-portal code." },
    { q: "An If-Match precondition did not hold. Which code?", options: ["409 Conflict", "412 Precondition Failed", "428 Precondition Required", "416 Range Not Satisfiable"], answer: 2, hint: "428 is when the conditional header is missing entirely.", explain: "412 Precondition Failed; fetch the current version and retry." },
    { q: "The requested byte range lies outside the resource. Which code?", options: ["206 Partial Content", "412 Precondition Failed", "416 Range Not Satisfiable", "414 URI Too Long"], answer: 3, hint: "206 is the success answer to a Range request.", explain: "416 Range Not Satisfiable." },
]

hs_question : U64, U64 -> HsQuestion
hs_question = |campaign, round| {
    tier = if campaign > 2 { 2 } else { campaign }
    slot = if campaign > 2 { (round + campaign) % 6 } else { round }
    match List.get(hs_questions, tier * 6 + slot) {
        Ok(question) => question
        Err(_) => { q: "404 belongs to which class?", options: ["success", "redirection", "client error", "server error"], answer: 3, hint: "The first digit names the class.", explain: "4xx is client error." }
    }
}

hs_digit : Str -> U64
hs_digit = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

hs_answer_number : List(Str) -> U64
hs_answer_number = |words| if List.len(words) == 2 { hs_digit(List.get(words, 1) ?? "") } else { 0 }

hs_clear_game : Model -> Model
hs_clear_game = |model| {
    ..model,
    game_state: 0,
    game_campaign: 0,
    game_round: 0,
    game_score: 0,
    game_lives: 0,
    game_streak: 0,
    game_correct: 0,
    game_hints: 0,
    game_hint: Bool.False,
    game_can_undo: Bool.False,
    game_prev_state: 0,
    game_prev_round: 0,
    game_prev_score: 0,
    game_prev_lives: 0,
    game_prev_streak: 0,
    game_prev_correct: 0,
    game_prev_hints: 0,
    game_prev_hint: Bool.False,
    game_prev_message: "",
}

hs_start : Model, U64 -> Model
hs_start = |model, campaign| {
    ..hs_clear_game(model),
    ok: Bool.True,
    game_state: 1,
    game_campaign: campaign,
    game_lives: 3,
    message: "Goal: campaign ${(campaign + 1).to_str()}, 6 rounds, 3 lives, 5+ correct wins; 3 wrong answers lose. Answer 1-4 (answers are final); hint costs 30 points once you have earned them.",
}

hs_next : Model -> Model
hs_next = |model| if model.game_state == 2 or model.game_state == 3 {
    hs_start(model, model.game_campaign + 1)
} else if model.game_state == 1 {
    Commands.fail(model, "Finish this campaign first: answer, hint, or quit.")
} else {
    Commands.fail(model, "No finished challenge to advance from. Type play to start.")
}

hs_quit : Model -> Model
hs_quit = |model| if model.game_state == 0 {
    Commands.fail(model, "No challenge is running. Type play to start one.")
} else {
    { ..hs_clear_game(model), ok: Bool.True, message: "Challenge quit. ${help}" }
}

hs_hint : Model -> Model
hs_hint = |model| if model.game_state != 1 {
    Commands.fail(model, "Hints need a running challenge. Type play to start one.")
} else if model.game_hint {
    Commands.fail(model, "This round's hint is already shown; it is not charged twice.")
} else if model.game_score < 30 {
    Commands.fail(model, "A hint costs 30 points and your score is ${model.game_score.to_str()}; earn points with a correct answer first. Hints are never free.")
} else {
    question = hs_question(model.game_campaign, model.game_round)
    {
        ..model,
        ok: Bool.True,
        game_hint: Bool.True,
        game_hints: model.game_hints + 1,
        game_score: model.game_score - 30,
        message: "Hint (-30): ${question.hint}",
    }
}

## Answers are final: a verdict reveals the correct option, so taking an
## answer back would refund lives, score and information already seen, and
## could resurrect a finished campaign. The command stays recognized so
## typing it explains itself instead of failing silently. The prev_* fields
## remain in the snapshot format for compatibility but are never replayed.
hs_undo : Model -> Model
hs_undo = |model| if model.game_state == 0 {
    Commands.fail(model, "Nothing to undo: no challenge is running. Type play to start one.")
} else {
    Commands.fail(model, "Undo is off: answers are final because the verdict already revealed the correct option. Keep answering, or quit.")
}

hs_grade : U64, U64 -> Str
hs_grade = |correct, hints| if correct == 6 and hints == 0 {
    "S"
} else if correct == 6 {
    "A"
} else if correct == 5 {
    "B"
} else if correct == 4 {
    "C"
} else if correct == 3 {
    "D"
} else {
    "F"
}

hs_answer : Model, U64 -> Model
hs_answer = |model, choice| if model.game_state != 1 {
    Commands.fail(model, "No challenge is running. Type play to start one, then answer 1-4.")
} else if choice < 1 or choice > 4 {
    Commands.fail(model, "Answer with a number from 1 to 4, like answer 2 or bare 2.")
} else {
    question = hs_question(model.game_campaign, model.game_round)
    tier = if model.game_campaign > 2 { 2 } else { model.game_campaign }
    right = choice == question.answer
    points = if right { 100 + 20 * tier + 10 * model.game_round + 10 * model.game_streak } else { 0 }
    score = model.game_score + points
    lives = if right { model.game_lives } else if model.game_lives > 0 { model.game_lives - 1 } else { 0 }
    correct = if right { model.game_correct + 1 } else { model.game_correct }
    streak = if right { model.game_streak + 1 } else { 0 }
    round = model.game_round + 1
    finished = lives == 0 or round >= 6
    won = finished and lives > 0 and correct >= 5
    state = if !finished { 1 } else if won { 2 } else { 3 }
    correct_option = List.get(question.options, question.answer - 1) ?? ""
    verdict = if right {
        "Correct! +${points.to_str()}. ${question.explain}"
    } else {
        "Wrong: the answer was ${question.answer.to_str()}) ${correct_option}. ${question.explain}"
    }
    warning = if finished {
        ""
    } else if lives == 1 and round == 5 {
        " DANGER: last life and final round!"
    } else if lives == 1 {
        " DANGER: last life!"
    } else if round == 5 {
        " Final round next."
    } else {
        ""
    }
    ending = if won {
        " Challenge won! Grade ${hs_grade(correct, model.game_hints)}: ${correct.to_str()}/6 correct, score ${score.to_str()}, ${lives.to_str()} lives left. Type next for a harder campaign."
    } else if finished and lives == 0 {
        " Challenge lost: out of lives. Grade ${hs_grade(correct, model.game_hints)}: ${correct.to_str()}/6 correct, score ${score.to_str()}. Type next to try a harder campaign, or play to retry."
    } else if finished {
        " Challenge lost: ${correct.to_str()}/6 correct is below the 5 needed to win. Grade ${hs_grade(correct, model.game_hints)}, score ${score.to_str()}. Type next for a harder campaign, or play to retry."
    } else {
        ""
    }
    {
        ..model,
        ok: Bool.True,
        message: "${verdict}${warning}${ending}",
        game_state: state,
        game_round: round,
        game_score: score,
        game_lives: lives,
        game_streak: streak,
        game_correct: correct,
        game_hint: Bool.False,
        game_can_undo: Bool.True,
        game_prev_state: model.game_state,
        game_prev_round: model.game_round,
        game_prev_score: model.game_score,
        game_prev_lives: model.game_lives,
        game_prev_streak: model.game_streak,
        game_prev_correct: model.game_correct,
        game_prev_hints: model.game_hints,
        game_prev_hint: model.game_hint,
        game_prev_message: model.message,
    }
}

hs_option_line : HsQuestion, U64 -> Str
hs_option_line = |question, n| {
    option = List.get(question.options, n - 1) ?? ""
    "${n.to_str()}) ${option}"
}

hs_game_lines : Model -> List(Str)
hs_game_lines = |model| if model.game_state == 1 {
    question = hs_question(model.game_campaign, model.game_round)
    danger = if model.game_lives == 1 and model.game_round == 5 {
        ["DANGER: last life, final round!"]
    } else if model.game_lives == 1 {
        ["DANGER: last life!"]
    } else if model.game_round == 5 {
        ["FINAL ROUND"]
    } else {
        []
    }
    List.concat(
        List.concat(
            [
                "Challenge campaign ${(model.game_campaign + 1).to_str()} round ${(model.game_round + 1).to_str()}/6  Score ${model.game_score.to_str()}  Lives ${model.game_lives.to_str()}  Streak ${model.game_streak.to_str()}",
                "Goal: 5+ correct in 6 rounds wins (now ${model.game_correct.to_str()}/6); 3 wrong answers spend all lives and lose. Hint costs 30; answers are final.",
                "Q: ${question.q}",
                hs_option_line(question, 1),
                hs_option_line(question, 2),
                hs_option_line(question, 3),
                hs_option_line(question, 4),
            ],
            if model.game_hint { ["Hint: ${question.hint}"] } else { [] },
        ),
        List.concat(danger, [hs_buttons(model)]),
    )
} else {
    outcome = if model.game_state == 2 { "Challenge won!" } else { "Challenge lost." }
    [
        "${outcome} Campaign ${(model.game_campaign + 1).to_str()}  Grade ${hs_grade(model.game_correct, model.game_hints)}  Score ${model.game_score.to_str()}  Correct ${model.game_correct.to_str()}/6  Lives ${model.game_lives.to_str()}",
        "Type next for a harder campaign, play to restart, quit for the reference.",
        hs_buttons(model),
    ]
}

## Run a command sequence from a model; used by the challenge expects.
hs_run : Model, List(Str) -> Model
hs_run = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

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
expect snapshot(example(init(0))) == "status 404"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect snapshot(update(init(0), 1, "header cache-control: max-age=60")) == "header Cache-Control: max-age=60"
expect restore("header Cache-Control: max-age=60") == update(init(0), 1, "header cache-control: max-age=60")
expect restore(snapshot(update(init(0), 1, "codes 4"))) == update(init(0), 1, "codes 4xx")
expect restore(snapshot(update(init(0), 1, "header ETag"))) == update(init(0), 1, "header ETag")
expect restore("") == init(0) and snapshot(init(0)) == "" and restore("status 999") == init(0) and restore("help") == init(0)
expect view(restore(snapshot(example(init(0))))) == view(example(init(0)))
expect Str.contains(view(example(init(0))), "HTTP Status & Header Reference") and Str.contains(records(example(init(0))), "404 Not Found")
expect Str.contains(stdio_view(update(init(0), 1, "header Cache-Control: max-age=60")), "a 60-second (1m) freshness lifetime")
# Challenge mode: campaign 1 answers are 3,2,2,2,3,2 (bare and answer forms).
expect hs_run(init(0), ["play", "answer 3", "2", "2", "2", "3", "2"]).game_state == 2
expect hs_run(init(0), ["play", "answer 3", "2", "2", "2", "3", "2"]).game_score == 900
expect Str.contains(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2"]).message, "Challenge won! Grade S")
expect hs_run(init(0), ["play", "3"]).game_score == 100 and hs_run(init(0), ["play", "3"]).game_round == 1
# Three wrong answers spend all lives and lose the challenge.
expect hs_run(init(0), ["play", "1", "1", "1"]).game_state == 3 and hs_run(init(0), ["play", "1", "1", "1"]).game_lives == 0
expect Str.contains(hs_run(init(0), ["play", "1", "1", "1"]).message, "Challenge lost: out of lives")
expect List.contains(lines(hs_run(init(0), ["play", "1", "1"])), "DANGER: last life!")
expect List.contains(lines(hs_run(init(0), ["play", "3", "2", "2", "2", "3"])), "FINAL ROUND")
# Finishing below five correct loses even with a life left.
expect hs_run(init(0), ["play", "3", "2", "2", "2", "1", "1"]).game_state == 3 and hs_run(init(0), ["play", "3", "2", "2", "2", "1", "1"]).game_lives == 1
# Hint costs 30 once per round; answers are final, undo refunds nothing.
expect hs_run(init(0), ["play", "3", "hint"]).game_score == 70 and hs_run(init(0), ["play", "3", "hint", "hint"]).game_score == 70
expect !hs_run(init(0), ["play", "3", "undo"]).ok and hs_run(init(0), ["play", "3", "undo"]).game_score == 100 and hs_run(init(0), ["play", "3", "undo"]).game_round == 1
expect !hs_run(init(0), ["play", "1", "1", "1", "undo"]).ok and hs_run(init(0), ["play", "1", "1", "1", "undo"]).game_state == 3 and hs_run(init(0), ["play", "1", "1", "1", "undo"]).game_lives == 0
expect !hs_run(init(0), ["play", "undo"]).ok
# next is refused mid-game and escalates after a win or a loss.
expect !hs_run(init(0), ["play", "next"]).ok and hs_run(init(0), ["play", "next"]).game_round == 0
expect hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "next"]).game_campaign == 1
expect Str.contains(Str.join_with(lines(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "next"])), " "), "campaign 2 round 1/6")
expect hs_run(init(0), ["play", "1", "1", "1", "next"]).game_state == 1 and hs_run(init(0), ["play", "1", "1", "1", "next"]).game_campaign == 1
# Lookups are refused mid-challenge; quit returns to the reference.
expect !hs_run(init(0), ["play", "status 404"]).ok and hs_run(init(0), ["play", "status 404"]).game_state == 1
expect hs_run(init(0), ["play", "quit", "status 404"]).game_state == 0
expect List.first(lines(hs_run(init(0), ["play", "quit", "status 404"]))) == Ok("404 Not Found, client error, retrying unchanged is pointless")
expect List.first(lines(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "status 200"]))) == Ok("200 OK, success, nothing to retry")
# The plaintext button row remains in stdio and challenge records; bare numbers answer.
expect Str.contains(stdio_view(init(0)), "Buttons: [Play] [Example] [Help]")
expect List.contains(lines(hs_run(init(0), ["play"])), "Buttons: [1] [2] [3] [4] [Quit]") and List.contains(lines(hs_run(init(0), ["play", "3"])), "Buttons: [1] [2] [3] [4] [Hint] [Quit]")
expect !hs_run(init(0), ["answer 2"]).ok and !hs_run(init(0), ["play", "answer 9"]).ok
# Challenge snapshots round-trip mid-game; legacy snapshots restore game-off.
expect restore(snapshot(hs_run(init(0), ["play", "3", "hint"]))) == hs_run(init(0), ["play", "3", "hint"])
expect restore(snapshot(hs_run(init(0), ["status 404", "play", "1"]))) == hs_run(init(0), ["status 404", "play", "1"])
expect restore("status 404").game_state == 0 and restore("codes 4xx").game_state == 0 and snapshot(hs_run(init(0), ["play", "quit"])) == ""

# Second pass: every advertised button label dispatches exactly as typed,
# in the state where it is advertised.
expect hs_run(init(0), ["Try an example"]).kind == 1 and hs_run(init(0), ["Play"]).game_state == 1 and hs_run(init(0), ["Example"]).kind == 1 and hs_run(init(0), ["Help"]).ok
expect List.all(["1", "2", "3", "4"], |label| hs_run(init(0), ["play", label]).ok and hs_run(init(0), ["play", label]).game_round == 1)
expect hs_run(init(0), ["play", "3", "Hint"]).ok and hs_run(init(0), ["play", "Quit"]).game_state == 0
expect List.contains(lines(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2"])), "Buttons: [Next] [Play] [Quit] [Example]")
expect hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "Next"]).game_campaign == 1 and hs_run(init(0), ["play", "1", "1", "1", "Play"]).game_state == 1 and hs_run(init(0), ["play", "1", "1", "1", "Quit"]).game_state == 0 and hs_run(init(0), ["play", "1", "1", "1", "Example"]).kind == 1
# Capitalized and bracketed commands dispatch; extra words never act.
expect List.first(lines(update(init(0), 1, "STATUS 404"))) == Ok("404 Not Found, client error, retrying unchanged is pointless")
expect update(init(0), 1, "[status] 404").kind == 1 and hs_run(init(0), ["[Play]", "[3]"]).game_score == 100 and hs_run(init(0), ["play", "ANSWER 2"]).game_round == 1
expect !update(example(init(0)), 1, "reset junk").ok and update(example(init(0)), 1, "reset junk").kind == 1
expect !hs_run(init(0), ["play", "3", "hint junk"]).ok and hs_run(init(0), ["play", "3", "hint junk"]).game_score == 100
expect !hs_run(init(0), ["play", "answer 2 junk"]).ok and hs_run(init(0), ["play", "answer 2 junk"]).game_round == 0
expect !update(init(0), 1, "status 404 junk").ok and !update(init(0), 1, "example junk").ok and !update(init(0), 1, "help junk").ok
# Hint is never free, and a running game cannot be wiped by play or reset.
expect !hs_run(init(0), ["play", "hint"]).ok and !hs_run(init(0), ["play", "hint"]).game_hint and hs_run(init(0), ["play", "hint"]).game_hints == 0
expect !hs_run(init(0), ["play", "1", "hint"]).ok and hs_run(init(0), ["play", "1", "hint"]).game_score == 0
expect !hs_run(init(0), ["play", "3", "play"]).ok and hs_run(init(0), ["play", "3", "play"]).game_score == 100 and hs_run(init(0), ["play", "3", "play"]).game_round == 1
expect !hs_run(init(0), ["play", "3", "reset"]).ok and hs_run(init(0), ["play", "3", "reset"]).game_state == 1 and hs_run(init(0), ["play", "3", "reset"]).game_score == 100
expect update(example(init(0)), 1, "Reset") == init(0) and hs_run(init(0), ["play", "3", "help"]).game_round == 1
# Goal line is present mid-challenge; snapshot text typed as a command is refused.
expect Str.contains(Str.join_with(lines(hs_run(init(0), ["play"])), " "), "Goal: 5+ correct in 6 rounds wins (now 0/6)")
expect !hs_run(init(0), ["hsq1 2 0 6 900 3 6 6 0 0 1 1 5 700 3 5 5 0 0 1 0 0|"]).ok and hs_run(init(0), ["hsq1 2 0 6 900 3 6 6 0 0 1 1 5 700 3 5 5 0 0 1 0 0|"]).game_state == 0
# Forged or tampered snapshots restore as init; reachable ones still restore.
expect restore("hsq1 2 0 6 9999 3 6 6 0 0 1 1 5 700 3 5 5 0 0 1 0 0|") == init(0)
expect restore("hsq1 2 0 6 900 99 6 6 0 0 1 1 5 700 3 5 5 0 0 1 0 0|") == init(0)
expect restore("hsq1 1 0 99 0 3 0 0 0 0 0 0 0 0 0 0 0 0 1 0 0|") == init(0)
expect restore("hsq1 3 0 3 0 0 0 0 0 0 1 1 2 0 1 0 0 0 0 1 0 0|").game_state == 3
expect restore(snapshot(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2"]))) == hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2"])
expect restore(snapshot(hs_run(init(0), ["play", "1", "1", "1"]))) == hs_run(init(0), ["play", "1", "1", "1"])
# Campaigns past the third rotate the hardest set instead of replaying it identically.
expect hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "next", "2", "4", "2", "3", "2", "4", "next", "2", "1", "2", "3", "2", "3", "next"]).game_campaign == 3
expect Str.contains(Str.join_with(lines(hs_run(init(0), ["play", "3", "2", "2", "2", "3", "2", "next", "2", "4", "2", "3", "2", "4", "next", "2", "1", "2", "3", "2", "3", "next"])), " "), "captive portal")
