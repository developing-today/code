import lib.RocText
import kit.Panel
import graph.Graph
import lib.RocJson
import lib.Line
import graph.Backup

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

Kv : { name : Str, value : Str }

RequestSpec : {
    method : Str,
    url : Str,
    params : List(Kv),
    headers : List(Kv),
    auth_kind : Str,
    auth_val : Str,
    body : Str,
}

SavedReq : {
    name : Str,
    req : RequestSpec,
}

Model : {
    req : RequestSpec,
    presets : List(SavedReq),
    history : List(Str),
    rev : U64,
    pinned : Bool,
    result : List(Str),
    message : Str,
    ok : Bool,
    game_level : U64,
    game_score : U64,
    game_lives : U64,
    game_tries : U64,
    game_status : U64,
    game_hints : U64,
    game_streak : U64,
    game_pick : U64,
}

title : Str
title = "HTTP Request Craft"

app_id : Str
app_id = "http-request-craft"

help_text : Str
help_text = "Commands: method <GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS>, url <url>, param <k> <v>, del-param <k>, header <Name> <Value>, del-header <Name>, auth bearer <tok> | auth basic <user> | auth clear, body <raw>, show, validate, lint, curl, httpie, fetch, save/load/unsave <name>, presets/collection, history, pin, unpin, clear, example, reset, help. Challenge: play starts 8 rounds (3 lives; rounds 5-8 allow only 2 tries); guess <n> or a bare number answers, + / - / up / down move the pick and guess commits it, hint once per round (-15 award), score shows progress, quit leaves, next restarts after a win or loss."

max_cmd_bytes : U64
max_cmd_bytes = 4096

max_kvs : U64
max_kvs = 64

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

empty_req : RequestSpec
empty_req = {
    method: "GET",
    url: "",
    params: [],
    headers: [],
    auth_kind: "none",
    auth_val: "",
    body: "",
}

wants : Model -> Str
wants = |_model| "{}"

init : U64 -> Model
init = |_seed| {
    req: empty_req,
    presets: [],
    history: [],
    rev: 0,
    pinned: Bool.False,
    result: [],
    message: help_text,
    ok: Bool.True,
    game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: List.concat(model.result, challenge_lines(model)), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
## Button labels are verbatim commands, so the default-controls deck, the
## auto text box, and the Quake terminal all drive the identical parser.
## The +/-/up/down row makes the pick (and therefore a button-only win)
## reachable; guess commits the pick.
layout = |model, _w, _h| Panel.with_actions(panel(model), "example", [
    { id: "play", action: "play", label: "play" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "up", action: "up", label: "up" },
    { id: "down", action: "down", label: "down" },
    { id: "guess", action: "guess", label: "guess" },
    { id: "hint", action: "hint", label: "hint" },
    { id: "score", action: "score", label: "score" },
    { id: "quit", action: "quit", label: "quit" },
    { id: "next", action: "next", label: "next" },
    { id: "help", action: "help", label: "help" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

## Safe UTF-8 & Byte Helpers

bytes_of : Str -> { text : Str, bytes : List(U8), len : U64 }
bytes_of = |raw| {
    bs = Str.to_utf8(raw)
    { text: Str.from_utf8_lossy(bs), bytes: bs, len: List.len(bs) }
}

slice_str : List(U8), U64, U64 -> Str
slice_str = |bs, start, end| {
    if end <= start or start >= List.len(bs) {
        ""
    } else {
        Str.from_utf8_lossy(List.sublist(bs, { start, len: end - start }))
    }
}

is_horiz_space : U8 -> Bool
is_horiz_space = |b| b == 32 or b == 9

trim_left_idx : List(U8), U64, U64 -> U64
trim_left_idx = |bs, i, n| {
    if i >= n {
        n
    } else if RocText.is_space(List.get(bs, i) ?? 0) {
        trim_left_idx(bs, i + 1, n)
    } else {
        i
    }
}

trim_right_idx : List(U8), U64, U64 -> U64
trim_right_idx = |bs, s, e| {
    if e <= s {
        s
    } else if RocText.is_space(List.get(bs, e - 1) ?? 0) {
        trim_right_idx(bs, s, e - 1)
    } else {
        e
    }
}

trim_bytes : List(U8) -> List(U8)
trim_bytes = |bs| {
    n = List.len(bs)
    s = trim_left_idx(bs, 0, n)
    e = trim_right_idx(bs, s, n)
    if e <= s { [] } else { List.sublist(bs, { start: s, len: e - s }) }
}

trim_horiz_left : List(U8), U64, U64 -> U64
trim_horiz_left = |bs, i, n| {
    if i >= n {
        n
    } else if is_horiz_space(List.get(bs, i) ?? 0) {
        trim_horiz_left(bs, i + 1, n)
    } else {
        i
    }
}

to_lower_bytes : List(U8) -> List(U8)
to_lower_bytes = |bs| List.map(bs, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

to_upper_bytes : List(U8) -> List(U8)
to_upper_bytes = |bs| List.map(bs, |b| if b >= 97 and b <= 122 { b - 32 } else { b })

to_lower_str : Str -> Str
to_lower_str = |s| Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(s)))

to_upper_str : Str -> Str
to_upper_str = |s| Str.from_utf8_lossy(to_upper_bytes(Str.to_utf8(s)))

scan_non_space : List(U8), U64, U64 -> U64
scan_non_space = |bs, i, n| {
    if i >= n {
        n
    } else if RocText.is_space(List.get(bs, i) ?? 0) {
        i
    } else {
        scan_non_space(bs, i + 1, n)
    }
}

split_first_word : List(U8) -> { word : Str, rest : List(U8) }
split_first_word = |bs| {
    trimmed = trim_bytes(bs)
    n = List.len(trimmed)
    end = scan_non_space(trimmed, 0, n)
    word = slice_str(trimmed, 0, end)
    rest_start = trim_horiz_left(trimmed, end, n)
    rest = if rest_start >= n { [] } else { List.sublist(trimmed, { start: rest_start, len: n - rest_start }) }
    { word, rest }
}

## Keep raw CR/LF inside rest when splitting header name + value so validator can catch header injection!
split_first_word_keep_ctl : List(U8) -> { word : Str, rest : List(U8) }
split_first_word_keep_ctl = |bs| {
    n = List.len(bs)
    s = trim_horiz_left(bs, 0, n)
    end = scan_non_horiz(bs, s, n)
    word = slice_str(bs, s, end)
    rs = trim_horiz_left(bs, end, n)
    rest = if rs >= n { [] } else { List.sublist(bs, { start: rs, len: n - rs }) }
    { word, rest }
}

scan_non_horiz : List(U8), U64, U64 -> U64
scan_non_horiz = |bs, i, n| {
    if i >= n {
        n
    } else if is_horiz_space(List.get(bs, i) ?? 0) {
        i
    } else {
        scan_non_horiz(bs, i + 1, n)
    }
}

contains_sub : List(U8), List(U8) -> Bool
contains_sub = |hay, needle| {
    hn = List.len(hay)
    nn = List.len(needle)
    if nn == 0 {
        Bool.True
    } else if nn > hn {
        Bool.False
    } else {
        contains_sub_at(hay, needle, 0, hn - nn)
    }
}

contains_sub_at : List(U8), List(U8), U64, U64 -> Bool
contains_sub_at = |hay, needle, i, limit| {
    if match_at(hay, needle, i, 0, List.len(needle)) {
        Bool.True
    } else if i >= limit {
        Bool.False
    } else {
        contains_sub_at(hay, needle, i + 1, limit)
    }
}

match_at : List(U8), List(U8), U64, U64, U64 -> Bool
match_at = |hay, needle, hi, ni, nn| {
    if ni >= nn {
        Bool.True
    } else if (List.get(hay, hi + ni) ?? 0) != (List.get(needle, ni) ?? 0) {
        Bool.False
    } else {
        match_at(hay, needle, hi, ni + 1, nn)
    }
}

find_byte : List(U8), U8, U64, U64 -> [Some(U64), None]
find_byte = |bs, target, i, n| {
    if i >= n {
        None
    } else if (List.get(bs, i) ?? 0) == target {
        Some(i)
    } else {
        find_byte(bs, target, i + 1, n)
    }
}

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bs = Str.to_utf8(name)
    n = List.len(bs)
    if n == 0 or n > 32 {
        Bool.False
    } else {
        List.all(bs, |b| (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
    }
}

parse_u64_bytes : List(U8) -> Try(U64, [Bad])
parse_u64_bytes = |bs| {
    n = List.len(bs)
    if n == 0 or n > 18 {
        Err(Bad)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(_) => Err(Bad)
            Ok(v) =>
                if b >= 48 and b <= 57 {
                    Ok(v * 10 + U8.to_u64(b - 48))
                } else {
                    Err(Bad)
                }
        })
    }
}

parse_u64_str : Str -> Try(U64, [Bad])
parse_u64_str = |s| parse_u64_bytes(Str.to_utf8(s))

## RFC 3986 Percent-Encoding & Effective URL Composition

is_unreserved : U8 -> Bool
is_unreserved = |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 46 or b == 95 or b == 126

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

pct_encode : Str -> Str
pct_encode = |s| {
    out = List.fold(Str.to_utf8(s), [], |acc, b| {
        if is_unreserved(b) {
            List.append(acc, b)
        } else {
            List.concat(acc, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    Str.from_utf8_lossy(out)
}

compose_url : RequestSpec -> Str
compose_url = |req| {
    if req.url == "" or List.is_empty(req.params) {
        req.url
    } else {
        u_info = bytes_of(req.url)
        q_str = Str.join_with(List.map(req.params, |kv| "${pct_encode(kv.name)}=${pct_encode(kv.value)}"), "&")
        has_q = match find_byte(u_info.bytes, 63, 0, u_info.len) {
            Some(_) => Bool.True
            None => Bool.False
        }
        sep = if has_q { "&" } else { "?" }
        "${u_info.text}${sep}${q_str}"
    }
}

effective_headers : RequestSpec -> List(Kv)
effective_headers = |req| {
    if req.auth_kind == "bearer" {
        List.append(req.headers, { name: "Authorization", value: "Bearer ${req.auth_val}" })
    } else if req.auth_kind == "basic" {
        List.append(req.headers, { name: "Authorization", value: "Basic <base64(${req.auth_val}:<PASSWORD>)>" })
    } else {
        req.headers
    }
}

## RFC 9110 Validation & Security Conflict Lint

is_allowed_method : Str -> Bool
is_allowed_method = |m| {
    m == "GET" or m == "POST" or m == "PUT" or m == "PATCH" or m == "DELETE" or m == "HEAD" or m == "OPTIONS"
}

## RFC 9110 §5.6.2 tchar
is_tchar : U8 -> Bool
is_tchar = |b| {
    (b >= 48 and b <= 57)
    or (b >= 65 and b <= 90)
    or (b >= 97 and b <= 122)
    or b == 33 or b == 35 or b == 36 or b == 37 or b == 38 or b == 39 or b == 42 or b == 43
    or b == 45 or b == 46 or b == 94 or b == 95 or b == 96 or b == 124 or b == 126
}

is_valid_header_name : Str -> Bool
is_valid_header_name = |name| {
    bs = Str.to_utf8(name)
    List.len(bs) > 0 and List.all(bs, is_tchar)
}

has_crlf_or_ctl : Str -> Bool
has_crlf_or_ctl = |s| {
    bs = Str.to_utf8(s)
    List.any(bs, |b| b == 13 or b == 10 or b == 0 or (b < 32 and b != 9) or b == 127)
}

UrlInfo : {
    valid : Bool,
    scheme : Str,
    host : Str,
    err : Str,
}

parse_url_info : Str -> UrlInfo
parse_url_info = |raw| {
    bs = Str.to_utf8(raw)
    n = List.len(bs)
    if n == 0 {
        { valid: Bool.False, scheme: "", host: "", err: "URL is empty." }
    } else if List.any(bs, |b| b <= 32 or b == 127) {
        { valid: Bool.False, scheme: "", host: "", err: "URL contains whitespace or control characters." }
    } else {
        low = to_lower_bytes(bs)
        http_p = Str.to_utf8("http://")
        https_p = Str.to_utf8("https://")
        scheme_info = if n > 8 and match_at(low, https_p, 0, 0, 8) {
            { ok: Bool.True, scheme: "https", start: 8 }
        } else if n > 7 and match_at(low, http_p, 0, 0, 7) {
            { ok: Bool.True, scheme: "http", start: 7 }
        } else {
            { ok: Bool.False, scheme: "", start: 0 }
        }
        if !scheme_info.ok {
            { valid: Bool.False, scheme: "", host: "", err: "URL must start with http:// or https://." }
        } else {
            auth_end = scan_authority_end(bs, scheme_info.start, n)
            auth = List.sublist(bs, { start: scheme_info.start, len: auth_end - scheme_info.start })
            an = List.len(auth)
            if an == 0 {
                { valid: Bool.False, scheme: scheme_info.scheme, host: "", err: "URL is missing a host." }
            } else {
                # Handle IPv6 [::1]:port or host:port
                if (List.get(auth, 0) ?? 0) == 91 {
                    match find_byte(auth, 93, 1, an) {
                        None => { valid: Bool.False, scheme: scheme_info.scheme, host: "", err: "URL has unclosed IPv6 host bracket." }
                        Some(rb) => {
                            host = to_lower_str(slice_str(auth, 0, rb + 1))
                            if rb + 1 == an {
                                { valid: Bool.True, scheme: scheme_info.scheme, host, err: "" }
                            } else if (List.get(auth, rb + 1) ?? 0) == 58 {
                                check_port(scheme_info.scheme, host, List.sublist(auth, { start: rb + 2, len: an - (rb + 2) }))
                            } else {
                                { valid: Bool.False, scheme: scheme_info.scheme, host, err: "Unexpected characters after IPv6 host." }
                            }
                        }
                    }
                } else {
                    match find_byte(auth, 58, 0, an) {
                        None => { valid: Bool.True, scheme: scheme_info.scheme, host: to_lower_str(Str.from_utf8_lossy(auth)), err: "" }
                        Some(col) => {
                            host = to_lower_str(slice_str(auth, 0, col))
                            if host == "" {
                                { valid: Bool.False, scheme: scheme_info.scheme, host: "", err: "URL has empty host before port." }
                            } else {
                                check_port(scheme_info.scheme, host, List.sublist(auth, { start: col + 1, len: an - (col + 1) }))
                            }
                        }
                    }
                }
            }
        }
    }
}

scan_authority_end : List(U8), U64, U64 -> U64
scan_authority_end = |bs, i, n| {
    if i >= n {
        n
    } else {
        b = List.get(bs, i) ?? 0
        if b == 47 or b == 63 or b == 35 {
            i
        } else {
            scan_authority_end(bs, i + 1, n)
        }
    }
}

check_port : Str, Str, List(U8) -> UrlInfo
check_port = |scheme, host, port_bs| {
    match parse_u64_bytes(port_bs) {
        Ok(p) if p >= 1 and p <= 65535 => { valid: Bool.True, scheme, host, err: "" }
        _ => { valid: Bool.False, scheme, host, err: "URL port must be an integer 1..65535." }
    }
}

is_loopback_host : Str -> Bool
is_loopback_host = |h| h == "localhost" or h == "127.0.0.1" or h == "[::1]"

ValidationReport : {
    errors : List(Str),
    warnings : List(Str),
    has_crlf : Bool,
}

validate_request : RequestSpec -> ValidationReport
validate_request = |req| {
    e1 = if !is_allowed_method(req.method) {
        ["[ERROR] Invalid HTTP method '${req.method}'."]
    } else {
        []
    }
    uinfo = parse_url_info(req.url)
    e2 = if !uinfo.valid {
        List.append(e1, "[ERROR] Invalid URL: ${uinfo.err}")
    } else {
        e1
    }
    eff = effective_headers(req)
    hdr_check = List.fold(eff, { errs: e2, crlf: Bool.False, host_cnt: 0, cl_cnt: 0, has_auth: Bool.False, has_ct: Bool.False }, |acc, kv| {
        low_n = to_lower_str(kv.name)
        name_crlf = has_crlf_or_ctl(kv.name)
        val_crlf = has_crlf_or_ctl(kv.value)
        c1 = if name_crlf or val_crlf {
            List.append(acc.errs, "[ERROR] CR/LF or control-byte header injection detected in header '${Line.sanitize(kv.name)}'.")
        } else {
            acc.errs
        }
        c2 = if !name_crlf and !is_valid_header_name(kv.name) {
            List.append(c1, "[ERROR] Invalid RFC 9110 header field-name token '${kv.name}'.")
        } else {
            c1
        }
        {
            errs: c2,
            crlf: acc.crlf or name_crlf or val_crlf,
            host_cnt: acc.host_cnt + (if low_n == "host" { 1 } else { 0 }),
            cl_cnt: acc.cl_cnt + (if low_n == "content-length" { 1 } else { 0 }),
            has_auth: acc.has_auth or low_n == "authorization",
            has_ct: acc.has_ct or low_n == "content-type",
        }
    })
    e3 = if hdr_check.host_cnt > 1 {
        List.append(hdr_check.errs, "[ERROR] Duplicate Host header (${U64.to_str(hdr_check.host_cnt)} found).")
    } else {
        hdr_check.errs
    }
    e4 = if hdr_check.cl_cnt > 1 {
        List.append(e3, "[ERROR] Duplicate Content-Length header (${U64.to_str(hdr_check.cl_cnt)} found).")
    } else {
        e3
    }
    e5 = if uinfo.valid and hdr_check.has_auth and uinfo.scheme == "http" and !is_loopback_host(uinfo.host) {
        List.append(e4, "[ERROR] Insecure Authorization header over plaintext http:// to non-loopback host '${uinfo.host}'.")
    } else {
        e4
    }
    body_len = List.len(Str.to_utf8(req.body))
    w1 = if (req.method == "GET" or req.method == "HEAD") and body_len > 0 {
        ["[WARN] RFC 9110: ${req.method} request has a non-empty body (${U64.to_str(body_len)} bytes); semantics are undefined."]
    } else {
        []
    }
    w2 = if body_len > 0 and !hdr_check.has_ct {
        List.append(w1, "[WARN] Request body is set (${U64.to_str(body_len)} bytes) without a Content-Type header.")
    } else {
        w1
    }
    explicit_auth = List.any(req.headers, |kv| to_lower_str(kv.name) == "authorization")
    w3 = if explicit_auth and req.auth_kind != "none" {
        List.append(w2, "[WARN] Both explicit Authorization header and auth ${req.auth_kind} are configured.")
    } else {
        w2
    }
    { errors: e5, warnings: w3, has_crlf: hdr_check.crlf }
}

## Code Generators: cURL, HTTPie, and JS fetch()

shell_sq : Str -> Str
shell_sq = |s| {
    escaped = List.fold(Str.to_utf8(s), [], |acc, b| {
        if b == 39 {
            # Replace ' with '\''
            List.concat(acc, [39, 92, 39, 39])
        } else {
            List.append(acc, b)
        }
    })
    "'${Str.from_utf8_lossy(escaped)}'"
}

gen_snippet : RequestSpec, Str -> Try(List(Str), Str)
gen_snippet = |req, kind| {
    rep = validate_request(req)
    if rep.has_crlf {
        Err("Refusing to generate ${kind}: CR/LF header injection detected.")
    } else if req.url == "" {
        Err("Set a URL first (e.g. url https://api.example.com/v1/items).")
    } else {
        full_url = compose_url(req)
        eff = effective_headers(req)
        if kind == "curl" {
            h_parts = List.map(eff, |kv| "  -H ${shell_sq("${kv.name}: ${kv.value}")}")
            b_parts = if req.body == "" { [] } else { ["  --data-raw ${shell_sq(req.body)}"] }
            Ok(join_backslash(List.concat(["curl -X ${req.method} ${shell_sq(full_url)}"], List.concat(h_parts, b_parts))))
        } else if kind == "httpie" {
            h_parts = List.map(eff, |kv| "  ${shell_sq("${kv.name}:${kv.value}")}")
            b_parts = if req.body == "" { [] } else { ["  --raw ${shell_sq(req.body)}"] }
            Ok(join_backslash(List.concat(["http ${req.method} ${shell_sq(full_url)}"], List.concat(h_parts, b_parts))))
        } else {
            h_lines = if List.is_empty(eff) {
                []
            } else {
                pairs = List.map(eff, |kv| "    ${Line.json_quote(kv.name)}: ${Line.json_quote(kv.value)}")
                List.concat(["  headers: {"], List.concat(add_commas(pairs), ["  },"]))
            }
            b_lines = if req.body == "" { [] } else { ["  body: ${Line.json_quote(req.body)},"] }
            Ok(List.concat(
                ["fetch(${Line.json_quote(full_url)}, {", "  method: ${Line.json_quote(req.method)},"],
                List.concat(h_lines, List.concat(b_lines, ["});"])),
            ))
        }
    }
}

join_backslash : List(Str) -> List(Str)
join_backslash = |lines| {
    n = List.len(lines)
    List.fold(lines, { i: 0, out: [] }, |acc, ln| {
        suffix = if acc.i + 1 < n { " \\" } else { "" }
        { i: acc.i + 1, out: List.append(acc.out, "${ln}${suffix}") }
    }).out
}

add_commas : List(Str) -> List(Str)
add_commas = |items| {
    n = List.len(items)
    List.fold(items, { i: 0, out: [] }, |acc, s| {
        suffix = if acc.i + 1 < n { "," } else { "" }
        { i: acc.i + 1, out: List.append(acc.out, "${s}${suffix}") }
    }).out
}

## Display & Command Dispatch

render_request : RequestSpec -> List(Str)
render_request = |req| {
    full_url = if req.url == "" { "(unset)" } else { compose_url(req) }
    eff = effective_headers(req)
    h_lines = if List.is_empty(eff) {
        ["Headers: (none)"]
    } else {
        List.concat(["Headers (${U64.to_str(List.len(eff))}):"], List.map(eff, |kv| "  ${Line.sanitize(kv.name)}: ${Line.sanitize(kv.value)}"))
    }
    b_info = bytes_of(req.body)
    b_line = if b_info.len == 0 {
        "Body: (empty)"
    } else {
        "Body (${U64.to_str(b_info.len)} bytes): ${Line.sanitize(b_info.text)}"
    }
    rep = validate_request(req)
    v_line = "Validation: ${U64.to_str(List.len(rep.errors))} error(s), ${U64.to_str(List.len(rep.warnings))} warning(s)"
    List.concat(["Request: ${req.method} ${full_url}"], List.concat(h_lines, [b_line, v_line]))
}

fail : Model, Str -> Model
fail = |model, msg| { ..model, ok: Bool.False, message: msg }

push_hist : List(Str), Str -> List(Str)
push_hist = |hist, raw| {
    clean = Line.sanitize(raw)
    next = List.append(hist, clean)
    n = List.len(next)
    if n > max_history {
        List.drop_first(next, n - max_history)
    } else {
        next
    }
}

StepOut : { model : Model, render : Bool }

keep_out : Model -> StepOut
keep_out = |m| { model: m, render: Bool.False }

show_out : Model -> StepOut
show_out = |m| { model: m, render: Bool.True }

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    if List.len(Str.to_utf8(raw)) > max_cmd_bytes {
        fail(model, "Command exceeds 4096 UTF-8 bytes.")
    } else {
        spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 or b == 13 { 32 } else { b }))
        words = List.keep_if(Str.split_on(spaced, " "), |w| w != "")
        first = List.first(words) ?? ""
        cmd = Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(first)))
        if challenge_is_cmd(cmd) or challenge_is_number(cmd) or (model.game_status == 1 and cmd != "reset" and cmd != "help" and cmd != "?") {
            challenge_route(model, List.map_with_index(words, |w, i| if i == 0 { cmd } else { w }))
        } else {
            result = update_tool(model, pid, raw)
            if cmd == "reset" {
                result
            } else {
                { ..result, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick }
            }
        }
    }
}

update_tool : Model, U64, Str -> Model
update_tool = |model, _pid, raw| {
    info = bytes_of(raw)
    if info.len > max_cmd_bytes {
        fail(model, "Command exceeds 4096 UTF-8 bytes.")
    } else {
        first = split_first_word_keep_ctl(info.bytes)
        cmd = to_lower_str(first.word)
        step = if cmd == "" {
            keep_out(fail(model, "Enter a command. Try example or help."))
        } else if cmd == "help" or cmd == "?" {
            keep_out({ ..model, ok: Bool.True, message: help_text })
        } else if cmd == "reset" {
            keep_out(init(0))
        } else if cmd == "example" {
            run_example(model)
        } else if cmd == "method" {
            cmd_method(model, first.rest, info.text)
        } else if cmd == "url" {
            cmd_url(model, first.rest, info.text)
        } else if cmd == "param" {
            cmd_param(model, first.rest, info.text)
        } else if cmd == "del-param" {
            cmd_del_param(model, first.rest, info.text)
        } else if cmd == "header" {
            cmd_header(model, first.rest, info.text)
        } else if cmd == "del-header" {
            cmd_del_header(model, first.rest, info.text)
        } else if cmd == "auth" {
            cmd_auth(model, first.rest, info.text)
        } else if cmd == "body" {
            cmd_body(model, first.rest, info.text)
        } else if cmd == "show" {
            show_out({ ..model, ok: Bool.True, message: "Showing active HTTP request." })
        } else if cmd == "validate" or cmd == "lint" {
            keep_out(cmd_validate(model))
        } else if cmd == "curl" or cmd == "httpie" or cmd == "fetch" {
            keep_out(match gen_snippet(model.req, cmd) {
                Ok(lines) => { ..model, ok: Bool.True, result: lines, message: "Generated ${cmd} snippet." }
                Err(msg) => fail(model, msg)
            })
        } else if cmd == "clear" {
            keep_out({ ..model, req: empty_req, rev: model.rev + 1, history: push_hist(model.history, info.text), result: ["Cleared active request."], ok: Bool.True, message: "Cleared active request." })
        } else if cmd == "save" {
            keep_out(cmd_save(model, first.rest, info.text))
        } else if cmd == "load" {
            cmd_load(model, first.rest, info.text)
        } else if cmd == "presets" or cmd == "collection" {
            keep_out(cmd_presets(model))
        } else if cmd == "unsave" {
            keep_out(cmd_unsave(model, first.rest, info.text))
        } else if cmd == "history" {
            keep_out(cmd_history(model))
        } else if cmd == "pin" {
            keep_out({ ..model, pinned: Bool.True, rev: model.rev + 1, history: push_hist(model.history, info.text), result: ["Workspace pinned (persistence_hint: pinned_permanent)."], ok: Bool.True, message: "Pinned workspace." })
        } else if cmd == "unpin" {
            keep_out({ ..model, pinned: Bool.False, rev: model.rev + 1, history: push_hist(model.history, info.text), result: ["Workspace unpinned."], ok: Bool.True, message: "Unpinned workspace." })
        } else {
            keep_out(fail(model, "Unknown command '${first.word}'. Enter help for available commands."))
        }
        if step.render {
            { ..step.model, result: render_request(step.model.req) }
        } else {
            step.model
        }
    }
}

cmd_method : Model, List(U8), Str -> StepOut
cmd_method = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    m = to_upper_str(w.word)
    if !is_allowed_method(m) {
        keep_out(fail(model, "Invalid HTTP method '${w.word}'. Allowed: GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS."))
    } else {
        req = { ..model.req, method: m }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Set method to ${m}." })
    }
}

cmd_url : Model, List(U8), Str -> StepOut
cmd_url = |model, rest, raw_cmd| {
    u = Str.from_utf8_lossy(trim_bytes(rest))
    uinfo = parse_url_info(u)
    if !uinfo.valid {
        keep_out(fail(model, "Invalid URL: ${uinfo.err}"))
    } else {
        req = { ..model.req, url: u }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Set URL to ${u}." })
    }
}

cmd_param : Model, List(U8), Str -> StepOut
cmd_param = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" {
        keep_out(fail(model, "Usage: param <key> <value>"))
    } else if List.len(model.req.params) >= max_kvs {
        keep_out(fail(model, "Maximum of 64 query parameters reached."))
    } else {
        val = Str.from_utf8_lossy(trim_bytes(w.rest))
        next_params = List.append(model.req.params, { name: w.word, value: val })
        req = { ..model.req, params: next_params }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Added query param '${w.word}'." })
    }
}

cmd_del_param : Model, List(U8), Str -> StepOut
cmd_del_param = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" {
        keep_out(fail(model, "Usage: del-param <key>"))
    } else {
        kept = List.keep_if(model.req.params, |kv| kv.name != w.word)
        if List.len(kept) == List.len(model.req.params) {
            keep_out(fail(model, "Query param '${w.word}' not found."))
        } else {
            req = { ..model.req, params: kept }
            show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Removed query param '${w.word}'." })
        }
    }
}

cmd_header : Model, List(U8), Str -> StepOut
cmd_header = |model, rest, raw_cmd| {
    w = split_first_word_keep_ctl(rest)
    if w.word == "" {
        keep_out(fail(model, "Usage: header <Name> <Value>"))
    } else if List.len(model.req.headers) >= max_kvs {
        keep_out(fail(model, "Maximum of 64 headers reached."))
    } else {
        val = Str.from_utf8_lossy(w.rest)
        next_headers = List.append(model.req.headers, { name: w.word, value: val })
        req = { ..model.req, headers: next_headers }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Added header '${Line.sanitize(w.word)}'." })
    }
}

cmd_del_header : Model, List(U8), Str -> StepOut
cmd_del_header = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" {
        keep_out(fail(model, "Usage: del-header <Name>"))
    } else {
        target = to_lower_str(w.word)
        kept = List.keep_if(model.req.headers, |kv| to_lower_str(kv.name) != target)
        if List.len(kept) == List.len(model.req.headers) {
            keep_out(fail(model, "Header '${w.word}' not found."))
        } else {
            req = { ..model.req, headers: kept }
            show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Removed header '${w.word}'." })
        }
    }
}

cmd_auth : Model, List(U8), Str -> StepOut
cmd_auth = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    kind = to_lower_str(w.word)
    if kind == "clear" {
        req = { ..model.req, auth_kind: "none", auth_val: "" }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Cleared authorization." })
    } else if kind == "bearer" {
        tok = Str.from_utf8_lossy(trim_bytes(w.rest))
        if tok == "" {
            keep_out(fail(model, "Usage: auth bearer <token-placeholder>"))
        } else {
            req = { ..model.req, auth_kind: "bearer", auth_val: tok }
            show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Configured Bearer authorization placeholder." })
        }
    } else if kind == "basic" {
        user = split_first_word(w.rest).word
        if user == "" {
            keep_out(fail(model, "Usage: auth basic <username>"))
        } else {
            req = { ..model.req, auth_kind: "basic", auth_val: user }
            show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Configured Basic authorization for '${user}'." })
        }
    } else {
        keep_out(fail(model, "Usage: auth bearer <token-placeholder> | auth basic <user> | auth clear"))
    }
}

cmd_body : Model, List(U8), Str -> StepOut
cmd_body = |model, rest, raw_cmd| {
    body_str = Str.from_utf8_lossy(rest)
    req = { ..model.req, body: body_str }
    show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Updated request body." })
}

cmd_validate : Model -> Model
cmd_validate = |model| {
    rep = validate_request(model.req)
    ec = List.len(rep.errors)
    wc = List.len(rep.warnings)
    summary = "RFC 9110 validation: ${U64.to_str(ec)} error(s), ${U64.to_str(wc)} warning(s)."
    lines = if ec == 0 and wc == 0 {
        [summary, "OK: request passes all RFC 9110 syntax and security checks."]
    } else {
        List.concat([summary], List.concat(rep.errors, rep.warnings))
    }
    { ..model, result: lines, ok: ec == 0, message: summary }
}

cmd_save : Model, List(U8), Str -> Model
cmd_save = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" or !is_valid_name(w.word) {
        fail(model, "Usage: save <name> (1-32 chars: A-Z, a-z, 0-9, ., _, -).")
    } else {
        exists = List.any(model.presets, |p| p.name == w.word)
        if !exists and List.len(model.presets) >= max_presets {
            fail(model, "Maximum of 16 collection items reached.")
        } else {
            item = { name: w.word, req: model.req }
            next_presets = if exists {
                List.map(model.presets, |p| if p.name == w.word { item } else { p })
            } else {
                List.append(model.presets, item)
            }
            { ..model, presets: next_presets, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), result: ["Saved request '${w.word}' (${model.req.method} ${model.req.url})."], ok: Bool.True, message: "Saved request '${w.word}' to collection." }
        }
    }
}

cmd_load : Model, List(U8), Str -> StepOut
cmd_load = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" {
        keep_out(fail(model, "Usage: load <name>"))
    } else {
        found = List.fold(model.presets, None, |acc, p| match acc {
            Some(x) => Some(x)
            None => if p.name == w.word { Some(p) } else { None }
        })
        match found {
            None => keep_out(fail(model, "Saved request '${w.word}' not found."))
            Some(p) => show_out({ ..model, req: p.req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Loaded request '${w.word}'." })
        }
    }
}

cmd_unsave : Model, List(U8), Str -> Model
cmd_unsave = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" {
        fail(model, "Usage: unsave <name>")
    } else {
        kept = List.keep_if(model.presets, |p| p.name != w.word)
        if List.len(kept) == List.len(model.presets) {
            fail(model, "Saved request '${w.word}' not found.")
        } else {
            { ..model, presets: kept, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), result: ["Removed saved request '${w.word}'."], ok: Bool.True, message: "Removed '${w.word}' from collection." }
        }
    }
}

cmd_presets : Model -> Model
cmd_presets = |model| {
    if List.is_empty(model.presets) {
        { ..model, ok: Bool.True, result: ["No saved requests in collection."], message: "Collection is empty." }
    } else {
        lines = List.map(model.presets, |p| "${p.name}: ${p.req.method} ${compose_url(p.req)}")
        { ..model, ok: Bool.True, result: lines, message: "${U64.to_str(List.len(model.presets))} saved request(s) in collection." }
    }
}

cmd_history : Model -> Model
cmd_history = |model| {
    if List.is_empty(model.history) {
        { ..model, ok: Bool.True, result: ["No command history yet."], message: "History is empty." }
    } else {
        indexed = List.fold(model.history, { idx: 1, out: [] }, |acc, h| {
            { idx: acc.idx + 1, out: List.append(acc.out, "${U64.to_str(acc.idx)}. ${h}") }
        })
        { ..model, ok: Bool.True, result: indexed.out, message: "${U64.to_str(List.len(model.history))} recent command(s)." }
    }
}

run_example : Model -> StepOut
run_example = |model| {
    ex_req : RequestSpec
    ex_req = {
        method: "POST",
        url: "https://api.example.com/v1/events",
        params: [{ name: "dry_run", value: "false" }],
        headers: [
            { name: "Content-Type", value: "application/json" },
            { name: "Accept", value: "application/json" },
        ],
        auth_kind: "bearer",
        auth_val: "<API_TOKEN>",
        body: "{\"event\":\"deploy\",\"env\":\"prod\"}",
    }
    show_out({
        ..model,
        req: ex_req,
        rev: model.rev + 1,
        history: push_hist(model.history, "example"),
        ok: Bool.True,
        message: "Loaded example POST https://api.example.com/v1/events request.",
    })
}

## Persistence Hint, id.workspace/v1 Snapshot/Restore, Graph Proposal, id.backup/v2 Manifest

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or model.game_status != 0 or !List.is_empty(model.presets) or model.req.url != "" {
        "auto_saved"
    } else {
        "ephemeral"
    }
}

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"

jobj : List(Str) -> Str
jobj = |pairs| "{${Str.join_with(pairs, ",")}}"

encode_kv_json : Kv -> Str
encode_kv_json = |kv| jobj([
    "\"name\":${jq(kv.name)}",
    "\"value\":${jq(kv.value)}",
])

encode_req_json : RequestSpec -> Str
encode_req_json = |r| jobj([
    "\"method\":${jq(r.method)}",
    "\"url\":${jq(r.url)}",
    "\"params\":${jarr(List.map(r.params, encode_kv_json))}",
    "\"headers\":${jarr(List.map(r.headers, encode_kv_json))}",
    "\"auth_kind\":${jq(r.auth_kind)}",
    "\"auth_val\":${jq(r.auth_val)}",
    "\"body\":${jq(r.body)}",
])

encode_preset_json : SavedReq -> Str
encode_preset_json = |p| jobj([
    "\"name\":${jq(p.name)}",
    "\"req\":${encode_req_json(p.req)}",
])

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"req\":${encode_req_json(model.req)}",
    "\"presets\":${jarr(List.map(model.presets, encode_preset_json))}",
    "\"history\":${jarr(List.map(model.history, jq))}",
    "\"game\":${jq(challenge_state_text(model))}",
])

snapshot : Model -> Str
snapshot = |model| {
    if model.game_status == 0 and model.rev == 0 and !model.pinned and List.is_empty(model.presets) and model.req.url == "" and model.req.body == "" {
        ""
    } else {
        workspace_snapshot_json(model)
    }
}

j_str : RocJson, Str -> Try(Str, [Bad])
j_str = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_u64 : RocJson, Str -> Try(U64, [Bad])
j_u64 = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => parse_u64_str(ns)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_bool : RocJson, Str -> Try(Bool, [Bad])
j_bool = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_arr : RocJson, Str -> Try(List(RocJson), [Bad])
j_arr = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(arr) => Ok(arr)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_obj : RocJson, Str -> Try(RocJson, [Bad])
j_obj = |j, k| match RocJson.get(j, k) {
    Ok(v) => Ok(v)
    Err(_) => Err(Bad)
}

bind : Try(a, [Bad]), (a -> Try(b, [Bad])) -> Try(b, [Bad])
bind = |res, f| match res {
    Ok(v) => f(v)
    Err(_) => Err(Bad)
}

decode_kv_json : RocJson -> Try(Kv, [Bad])
decode_kv_json = |j|
    bind(j_str(j, "name"), |name|
        bind(j_str(j, "value"), |value|
            Ok({ name, value })
        )
    )

decode_kv_list : List(RocJson) -> Try(List(Kv), [Bad])
decode_kv_list = |arr| {
    if List.len(arr) > max_kvs {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(list) => match decode_kv_json(item) {
                Ok(kv) => Ok(List.append(list, kv))
                Err(_) => Err(Bad)
            }
        })
    }
}

decode_req_json : RocJson -> Try(RequestSpec, [Bad])
decode_req_json = |j|
    bind(j_str(j, "method"), |method|
        if !is_allowed_method(method) {
            Err(Bad)
        } else {
            bind(j_str(j, "url"), |url|
                bind(j_arr(j, "params"), |p_arr|
                    bind(decode_kv_list(p_arr), |params|
                        bind(j_arr(j, "headers"), |h_arr|
                            bind(decode_kv_list(h_arr), |headers|
                                bind(j_str(j, "auth_kind"), |auth_kind|
                                    bind(j_str(j, "auth_val"), |auth_val|
                                        bind(j_str(j, "body"), |body|
                                            Ok({ method, url, params, headers, auth_kind, auth_val, body })
                                        )
                                    )
                                )
                            )
                        )
                    )
                )
            )
        }
    )

decode_preset_json : RocJson -> Try(SavedReq, [Bad])
decode_preset_json = |j|
    bind(j_str(j, "name"), |name|
        if !is_valid_name(name) {
            Err(Bad)
        } else {
            bind(j_obj(j, "req"), |jr|
                bind(decode_req_json(jr), |req|
                    Ok({ name, req })
                )
            )
        }
    )

decode_str_list : List(RocJson), U64 -> Try(List(Str), [Bad])
decode_str_list = |arr, limit| {
    if List.len(arr) > limit {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(list) => match RocJson.as_string(item) {
                Ok(s) => Ok(List.append(list, s))
                Err(_) => Err(Bad)
            }
        })
    }
}

decode_workspace : RocJson -> Try(Model, [Bad])
decode_workspace = |root|
    bind(j_str(root, "schema"), |sc|
        bind(j_u64(root, "v"), |ver|
            bind(j_str(root, "app_id"), |aid|
                if sc != "id.workspace/v1" or ver != 1 or aid != app_id {
                    Err(Bad)
                } else {
                    bind(j_u64(root, "rev"), |rev|
                        bind(j_bool(root, "pinned"), |pinned|
                            bind(j_obj(root, "req"), |jr|
                                bind(decode_req_json(jr), |req|
                                    bind(j_arr(root, "presets"), |p_arr|
                                        if List.len(p_arr) > max_presets {
                                            Err(Bad)
                                        } else {
                                            bind(
                                                List.fold(p_arr, Ok([]), |acc, item| match acc {
                                                    Err(_) => Err(Bad)
                                                    Ok(list) => match decode_preset_json(item) {
                                                        Ok(p) => Ok(List.append(list, p))
                                                        Err(_) => Err(Bad)
                                                    }
                                                }),
                                                |presets|
                                                    bind(j_arr(root, "history"), |h_arr|
                                                        bind(decode_str_list(h_arr, max_history), |history|
                                                            Ok({
                                                                req,
                                                                presets,
                                                                history,
                                                                rev,
                                                                pinned,
                                                                result: render_request(req),
                                                                message: "Restored workspace (rev ${U64.to_str(rev)}, ${U64.to_str(List.len(presets))} saved).",
                                                                ok: Bool.True,
                                                                        game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1,
                                                            })
                                                        )
                                                    ),
                                            )
                                        }
                                    )
                                )
                            )
                        )
                    )
                }
            )
        )
    )

restore : Str -> Model
restore = |raw| {
    if raw == "" {
        init(0)
    } else {
        match RocJson.decode_bounded(raw, max_snapshot_bytes) {
            Err(_) => init(0)
            Ok(root) => match decode_workspace(root) {
                Ok(m) => challenge_apply_state(m, match j_str(root, "game") { Ok(v) => v Err(_) => "" })
                Err(_) => init(0)
            }
        }
    }
}

build_graph_proposal : Model, Str -> Str
build_graph_proposal = |model, ws_json| {
    hint = persistence_hint(model)
    base_ops = [
        Document("id.workspace/v1:${app_id}:active", ws_json),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", app_id),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", U64.to_i64_wrap(model.rev)),
        BoolProperty("$0", "pinned", model.pinned),
    ]
    all_ops = List.fold(model.presets, { idx: 1, ops: base_ops }, |acc, p| {
        if acc.idx > 12 {
            acc
        } else {
            p_ref = "$${U64.to_str(acc.idx)}"
            p_doc = Document("id.workspace/v1:${app_id}:preset:${p.name}", "${p.req.method} ${p.req.url}")
            p_link = Link("$0", "has_preset", p_ref, p.name, Bool.False)
            { idx: acc.idx + 1, ops: List.concat(acc.ops, [p_doc, p_link]) }
        }
    }).ops
    match Graph.plan_with_limits(all_ops, { operations: 64, bytes: 65536 }) {
        Ok(plan_json) => plan_json
        Err(_) => "{\"operations\":[]}"
    }
}

build_backup_manifest_json : Model, Str, Str -> Str
build_backup_manifest_json = |model, gp_str, ws_str|
    Backup.manifest_json(app_id, "${app_id}-rev-${U64.to_str(model.rev)}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp_str),
        Backup.artifact("instances/${app_id}/workspace.json", "application/json", ws_str),
    ])

records : Model -> Str
records = |model| {
    ws_json = workspace_snapshot_json(model)
    ws_info = bytes_of(ws_json)
    gp_str = build_graph_proposal(model, ws_info.text)
    gp_info = bytes_of(gp_str)
    hint = persistence_hint(model)
    presets_summary = jarr(List.map(model.presets, |p| jobj([
        "\"name\":${jq(p.name)}",
        "\"method\":${jq(p.req.method)}",
        "\"url\":${jq(p.req.url)}",
    ])))
    ws_export = jobj([
        "\"schema\":\"id.workspace/v1\"",
        "\"app_id\":${jq(app_id)}",
        "\"rev\":${U64.to_str(model.rev)}",
        "\"pinned\":${jbool(model.pinned)}",
        "\"preset_count\":${U64.to_str(List.len(model.presets))}",
        "\"history_count\":${U64.to_str(List.len(model.history))}",
        "\"presets\":${presets_summary}",
        "\"history\":${jarr(List.map(model.history, jq))}",
    ])
    backup_obj = build_backup_manifest_json(model, gp_info.text, ws_info.text)
    jobj([
        "\"app_id\":${jq(app_id)}",
        "\"message\":${jq(model.message)}",
        "\"ok\":${jbool(model.ok)}",
        "\"lines\":${jarr(List.map(model.result, jq))}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${jq(hint)}",
        "\"workspace_export\":${ws_export}",
        "\"graph_proposal\":${jq(gp_info.text)}",
        "\"backup_manifest\":${backup_obj}",
    ])
}

## Unit & Property Tests (30 genuine expects)

expect wants(init(0)) == "{}"

expect persistence_hint(init(0)) == "ephemeral"

expect snapshot(init(0)) == ""

expect restore("") == init(0)

# 5. method sets valid method (case-insensitive) and rejects invalid method
expect {
    m1 = update(init(0), 1, "method post")
    m2 = update(m1, 1, "method BREW")
    m1.ok and m1.req.method == "POST" and !m2.ok and m2.req.method == "POST"
}

# 6. url validates http/https and rejects invalid scheme or port
expect {
    m1 = update(init(0), 1, "url https://api.example.com:8443/v1/users")
    m2 = update(m1, 1, "url ftp://example.com/file")
    m3 = update(m1, 1, "url https://example.com:70000/bad")
    m1.ok and !m2.ok and !m3.ok
}

# 7. param percent-encodes values and composes query string cleanly
expect {
    m1 = update(init(0), 1, "url https://api.example.com/search")
    m2 = update(m1, 1, "param q hello world&more")
    m3 = update(m2, 1, "param page 2")
    compose_url(m3.req) == "https://api.example.com/search?q=hello%20world%26more&page=2"
}

# 8. del-param removes matching query parameter
expect {
    m1 = update(init(0), 1, "url https://api.example.com/search")
    m2 = update(m1, 1, "param q test")
    m3 = update(m2, 1, "del-param q")
    m3.ok and List.is_empty(m3.req.params)
}

# 9. header and case-insensitive del-header
expect {
    m1 = update(init(0), 1, "header X-Request-Id abc-123")
    m2 = update(m1, 1, "del-header x-request-id")
    m1.ok and List.len(m1.req.headers) == 1 and m2.ok and List.is_empty(m2.req.headers)
}

# 10. auth bearer, auth basic, and auth clear
expect {
    m1 = update(init(0), 1, "auth bearer <TOKEN>")
    m2 = update(m1, 1, "auth basic alice")
    m3 = update(m2, 1, "auth clear")
    m1.req.auth_kind == "bearer" and m2.req.auth_kind == "basic" and m3.req.auth_kind == "none"
}

# 11. validate catches CR/LF header injection and curl refuses to emit
expect {
    m1 = update(init(0), 1, "url https://api.example.com/v1")
    m2 = update(m1, 1, "header X-Custom foo\r\nX-Evil: injected")
    m3 = update(m2, 1, "validate")
    m4 = update(m2, 1, "curl")
    joined = Str.to_utf8(Str.join_with(m3.result, "\n"))
    !m3.ok and contains_sub(joined, Str.to_utf8("CR/LF")) and !m4.ok
}

# 12. validate catches invalid RFC 9110 header field-name token
expect {
    m1 = update(init(0), 1, "url https://api.example.com/v1")
    m2 = update(m1, 1, "header Bad(Name) value")
    m3 = update(m2, 1, "lint")
    joined = Str.to_utf8(Str.join_with(m3.result, "\n"))
    !m3.ok and contains_sub(joined, Str.to_utf8("Invalid RFC 9110 header field-name"))
}

# 13. validate warns on GET/HEAD with non-empty body
expect {
    m1 = update(init(0), 1, "url https://api.example.com/v1")
    m2 = update(m1, 1, "header Content-Type application/json")
    m3 = update(m2, 1, "body {\"a\":1}")
    m4 = update(m3, 1, "validate")
    joined = Str.to_utf8(Str.join_with(m4.result, "\n"))
    m4.ok and contains_sub(joined, Str.to_utf8("GET request has a non-empty body"))
}

# 14. validate catches duplicate Host and Content-Length headers
expect {
    m1 = update(init(0), 1, "url https://api.example.com/v1")
    m2 = update(m1, 1, "header Host a.example.com")
    m3 = update(m2, 1, "header host b.example.com")
    m4 = update(m3, 1, "header Content-Length 5")
    m5 = update(m4, 1, "header content-length 10")
    m6 = update(m5, 1, "validate")
    joined = Str.to_utf8(Str.join_with(m6.result, "\n"))
    !m6.ok and contains_sub(joined, Str.to_utf8("Duplicate Host")) and contains_sub(joined, Str.to_utf8("Duplicate Content-Length"))
}

# 15. validate catches insecure Authorization over plaintext http:// non-loopback
expect {
    m1 = update(init(0), 1, "url http://api.example.com/v1")
    m2 = update(m1, 1, "auth bearer <SECRET>")
    m3 = update(m2, 1, "validate")
    joined = Str.to_utf8(Str.join_with(m3.result, "\n"))
    !m3.ok and contains_sub(joined, Str.to_utf8("Insecure Authorization header over plaintext http://"))
}

# 16. validate allows Authorization over http://localhost and http://127.0.0.1
expect {
    m1 = update(init(0), 1, "url http://127.0.0.1:8080/v1")
    m2 = update(m1, 1, "auth bearer <DEV_TOKEN>")
    m3 = update(m2, 1, "validate")
    m3.ok
}

# 17. validate warns when body is set without Content-Type
expect {
    m1 = update(init(0), 1, "method POST")
    m2 = update(m1, 1, "url https://api.example.com/v1")
    m3 = update(m2, 1, "body raw-payload")
    m4 = update(m3, 1, "validate")
    joined = Str.to_utf8(Str.join_with(m4.result, "\n"))
    m4.ok and contains_sub(joined, Str.to_utf8("without a Content-Type header"))
}

# 18. curl generator properly single-quote escapes apostrophes in body and headers
expect {
    m1 = update(init(0), 1, "method POST")
    m2 = update(m1, 1, "url https://api.example.com/notes")
    m3 = update(m2, 1, "header X-Note it's fine")
    m4 = update(m3, 1, "body {\"msg\":\"don't panic\"}")
    m5 = update(m4, 1, "curl")
    joined = Str.to_utf8(Str.join_with(m5.result, "\n"))
    m5.ok
    and contains_sub(joined, Str.to_utf8("curl -X POST 'https://api.example.com/notes'"))
    and contains_sub(joined, Str.to_utf8("it'\\''s fine"))
    and contains_sub(joined, Str.to_utf8("don'\\''t panic"))
}

# 19. httpie generator emits valid http command with headers and --raw
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "httpie")
    joined = Str.to_utf8(Str.join_with(m2.result, "\n"))
    m2.ok
    and contains_sub(joined, Str.to_utf8("http POST 'https://api.example.com/v1/events?dry_run=false'"))
    and contains_sub(joined, Str.to_utf8("'Content-Type:application/json'"))
    and contains_sub(joined, Str.to_utf8("--raw"))
}

# 20. fetch generator emits valid JS fetch() with JSON-escaped strings
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "fetch")
    joined = Str.to_utf8(Str.join_with(m2.result, "\n"))
    m2.ok
    and contains_sub(joined, Str.to_utf8("fetch(\"https://api.example.com/v1/events?dry_run=false\", {"))
    and contains_sub(joined, Str.to_utf8("method: \"POST\","))
    and contains_sub(joined, Str.to_utf8("\"Authorization\": \"Bearer <API_TOKEN>\""))
    and contains_sub(joined, Str.to_utf8("body: \"{\\\"event\\\":\\\"deploy\\\",\\\"env\\\":\\\"prod\\\"}\","))
}

# 21. example request passes RFC 9110 validation with 0 errors and 0 warnings
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "validate")
    joined = Str.to_utf8(Str.join_with(m2.result, "\n"))
    m2.ok and contains_sub(joined, Str.to_utf8("0 error(s), 0 warning(s)"))
}

# 22. save / load / collection / presets / unsave collection lifecycle
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "save deploy-hook")
    m3 = update(m2, 1, "clear")
    m4 = update(m3, 1, "load deploy-hook")
    m5 = update(m4, 1, "collection")
    m6 = update(m5, 1, "unsave deploy-hook")
    m2.ok and m4.ok and m4.req.method == "POST" and List.len(m5.result) == 1 and m6.ok and List.is_empty(m6.presets)
}

# 23. pin / unpin transitions persistence_hint cleanly
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "pin")
    m3 = update(m2, 1, "unpin")
    persistence_hint(m1) == "auto_saved"
    and persistence_hint(m2) == "pinned_permanent"
    and persistence_hint(m3) == "auto_saved"
}

# 24. history records commands and help does not bump rev
expect {
    m1 = update(init(0), 1, "method PUT")
    m2 = update(m1, 1, "help")
    m3 = update(m2, 1, "history")
    m1.rev == m2.rev and List.len(m3.result) == 1
}

# 25. lossless id.workspace/v1 snapshot/restore round-trip
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "save deploy")
    m3 = update(m2, 1, "pin")
    s1 = snapshot(m3)
    m4 = restore(s1)
    s2 = snapshot(m4)
    s1 == s2 and m4.pinned and List.len(m4.presets) == 1 and m4.req.url == "https://api.example.com/v1/events"
}

# 26. restore fails closed on corrupt JSON and wrong app_id
expect {
    restore("{broken") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"other\"}") == init(0)
}

# 27. records contains workspace_schema, persistence_hint, workspace_export, graph_proposal, backup_manifest
expect {
    m = update(update(init(0), 1, "example"), 1, "save p1")
    r = records(m)
    match RocJson.decode(r) {
        Err(_) => Bool.False
        Ok(obj) => {
            ws_ok = match j_str(obj, "workspace_schema") {
                Ok(s) => s == "id.workspace/v1"
                Err(_) => Bool.False
            }
            hint_ok = match j_str(obj, "persistence_hint") {
                Ok(s) => s == "auto_saved"
                Err(_) => Bool.False
            }
            gp_ok = match j_str(obj, "graph_proposal") {
                Ok(s) => contains_sub(Str.to_utf8(s), Str.to_utf8("\"operations\""))
                Err(_) => Bool.False
            }
            bm_ok = match RocJson.get(obj, "backup_manifest") {
                Ok(bm) => {
                    sc_ok = match j_str(bm, "schema") {
                        Ok(sc) => sc == "id.backup/v2"
                        Err(_) => Bool.False
                    }
                    dg_ok = match j_str(bm, "manifest_digest") {
                        Ok(dg) => List.len(Str.to_utf8(dg)) == 64
                        Err(_) => Bool.False
                    }
                    sc_ok and dg_ok
                }
                Err(_) => Bool.False
            }
            ws_ok and hint_ok and gp_ok and bm_ok
        }
    }
}

# 28. clear resets active request while preserving saved collection
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "save keep-me")
    m3 = update(m2, 1, "clear")
    m3.req.url == "" and List.len(m3.presets) == 1
}

# 29. IPv6 loopback [::1] allows http:// Authorization without insecure error
expect {
    m1 = update(init(0), 1, "url http://[::1]:8080/health")
    m2 = update(m1, 1, "auth bearer <LOCAL>")
    m3 = update(m2, 1, "validate")
    m3.ok
}

# 30. reset returns clean initial model
expect update(update(init(0), 1, "example"), 1, "reset") == init(0)

jq : Str -> Str
jq = |s| Line.json_quote(s)

## --- Challenge mode (lane UK, tranche DG) ----------------------------------
## Eight escalating rounds over this tool's own subject matter. Guess the
## exact whole-number answer: three tries a round (two from round 5),
## three lives a campaign, one hint a round shaves the award, streaks and
## surviving lives raise it. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The tool pauses while a round is live; quit leaves. Invalid guesses
## (non-numeric, zero, oversized, extra words) never consume a try.
challenge_prompt : U64 -> Str
challenge_prompt = |level| if level == 1 { "Status 204 No Content: which status class digit?" } else if level == 2 { "A request has 3 params, 4 headers and 1 auth entry: total items?" } else if level == 3 { "Default port for https when the URL omits it?" } else if level == 4 { "Default port for plain http when the URL omits it?" } else if level == 5 { "A 250-byte body sent in 100-byte chunks: how many chunks?" } else if level == 6 { "A 503 is retried 3 times after the first attempt: total attempts?" } else if level == 7 { "The header cap is 64 and 17 are set: slots remaining?" } else if level == 8 { "Content-Length is 1024 and 640 bytes arrived: bytes still missing?" } else { "No round." }

challenge_answer : U64 -> U64
challenge_answer = |level| if level == 1 { 2 } else if level == 2 { 8 } else if level == 3 { 443 } else if level == 4 { 80 } else if level == 5 { 3 } else if level == 6 { 4 } else if level == 7 { 47 } else if level == 8 { 384 } else { 0 }

challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "2xx is success." } else if level == 2 { "3 + 4 + 1." } else if level == 3 { "TLS port." } else if level == 4 { "The original web port." } else if level == 5 { "Ceiling of 250 / 100." } else if level == 6 { "First try plus retries." } else if level == 7 { "64 - 17." } else if level == 8 { "1024 - 640." } else { "No hint." }

challenge_tries_for : U64 -> U64
challenge_tries_for = |level| if level >= 5 { 2 } else { 3 }

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Hint: ${if m.game_hints >= 1 { "used" } else { "ready" }}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-round challenge."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["Challenge: type play to clear 8 rounds with 3 lives (rounds 5-8: only 2 tries). Guess the exact answer; hint helps once a round; next restarts after a win or loss."]
} else if m.game_status == 1 {
    danger = if m.game_tries == 1 and m.game_lives == 1 { ["DANGER: last try on your last life - a wrong guess ends the campaign!"] } else if m.game_tries == 1 { ["DANGER: last try this round - a wrong guess costs a life!"] } else { [] }
    List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level)}", challenge_score_text(m), "Guess with guess <n> or a bare number; + / - / up / down move the pick, guess commits it; hint, score, quit also work."], danger)
} else {
    [challenge_score_text(m), "Type next or play to run it again, quit to return to the tool, or score to re-read the result."]
}

challenge_finish : Model -> Model
challenge_finish = |m| { ..m, result: challenge_lines(m) }

challenge_start : Model -> Model
challenge_start = |m| challenge_finish({ ..m, game_level: 1, game_score: 0, game_lives: 3, game_tries: 3, game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Round 1/8: ${challenge_prompt(1)} Guess the exact whole number. 3 lives; rounds 5-8 allow only 2 tries." })

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-round challenge." }
} else {
    challenge_finish({ ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the tool." })
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 1 {
    { ..m, ok: Bool.False, message: "Hint already used this round (-15 already counted, no extra charge): ${challenge_hint(m.game_level)}" }
} else {
    challenge_finish({ ..m, game_hints: m.game_hints + 1, ok: Bool.True, message: "Hint (-15 award, once per round): ${challenge_hint(m.game_level)}" })
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    pick = if up { if m.game_pick + step > 999999 { 999999 } else { m.game_pick + step } } else if m.game_pick > step { m.game_pick - step } else { 1 }
    challenge_finish({ ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." })
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak
        paid = if award > 15 * m.game_hints { award - 15 * m.game_hints } else { 20 }
        if m.game_level >= 8 {
            bonus = 50 * m.game_lives
            score = m.game_score + paid + bonus
            challenge_finish({ ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, game_pick: guess, ok: Bool.True, message: "Correct! +${paid.to_str()} points plus ${bonus.to_str()} for ${m.game_lives.to_str()} surviving ${if m.game_lives == 1 { "life" } else { "lives" }}. YOU WIN! Final score: ${score.to_str()}. Type next to play again." })
        } else {
            next_level = m.game_level + 1
            score = m.game_score + paid
            escalation = if next_level == 5 { " Escalation: only 2 tries a round from here." } else { "" }
            challenge_finish({ ..m, game_level: next_level, game_score: score, game_tries: challenge_tries_for(next_level), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level)}${escalation}" })
        }
    } else {
        answer = challenge_answer(m.game_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            challenge_finish({ ..m, game_tries: tries, game_pick: guess, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} ${if tries == 1 { "try" } else { "tries" }} left this round." })
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            challenge_finish({ ..m, game_lives: lives, game_tries: challenge_tries_for(m.game_level), game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction} - round failed, the answer was ${answer.to_str()}. ${lives.to_str()} ${if lives == 1 { "life" } else { "lives" }} left; same round again: ${challenge_prompt(m.game_level)}" })
        } else {
            challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: guess, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry." })
        }
    }
}

challenge_parse : Str -> U64
challenge_parse = |s| {
    bs = Str.to_utf8(s)
    if List.is_empty(bs) or List.len(bs) > 9 {
        0
    } else {
        List.fold(bs, 0, |acc, b| if b >= 48 and b <= 57 { acc * 10 + U8.to_u64(b - 48) } else { 0 })
    }
}

challenge_is_number : Str -> Bool
challenge_is_number = |s| {
    bs = Str.to_utf8(s)
    !List.is_empty(bs) and List.all(bs, |b| b >= 48 and b <= 57)
}

## A real guess is 1..999999 written in digits only. Anything else
## (letters, sign, decimal point, zero, oversized) is rejected by the
## router without consuming a try, instead of parsing down to 0.
challenge_valid_guess : Str -> Bool
challenge_valid_guess = |s| challenge_is_number(s) and List.len(Str.to_utf8(s)) <= 6 and challenge_parse(s) >= 1

challenge_word : List(Str), U64 -> Str
challenge_word = |words, i| List.get(words, i) ?? ""

challenge_bad_args : Model, Str -> Model
challenge_bad_args = |model, usage| { ..model, ok: Bool.False, message: "Usage: ${usage} (no try used)." }

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| {
    cmd = challenge_word(words, 0)
    n = List.len(words)
    if cmd == "play" or cmd == "start" or cmd == "next" or cmd == "again" {
        if n != 1 {
            challenge_bad_args(model, cmd)
        } else if model.game_status == 1 {
            { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. ${cmd} restarts after a win or loss." }
        } else {
            challenge_start(model)
        }
    } else if cmd == "hint" or cmd == "clue" {
        if n != 1 { challenge_bad_args(model, "hint") } else { challenge_hint_cmd(model) }
    } else if cmd == "score" {
        if n != 1 { challenge_bad_args(model, "score") } else { challenge_finish({ ..model, ok: Bool.True, message: challenge_score_text(model) }) }
    } else if cmd == "quit" or cmd == "stop" {
        if n != 1 { challenge_bad_args(model, "quit") } else { challenge_quit(model) }
    } else if cmd == "+" or cmd == "more" {
        if n != 1 { challenge_bad_args(model, "+") } else { challenge_adjust(model, 1, Bool.True) }
    } else if cmd == "up" {
        if n != 1 { challenge_bad_args(model, "up") } else { challenge_adjust(model, 10, Bool.True) }
    } else if cmd == "-" or cmd == "less" {
        if n != 1 { challenge_bad_args(model, "-") } else { challenge_adjust(model, 1, Bool.False) }
    } else if cmd == "down" {
        if n != 1 { challenge_bad_args(model, "down") } else { challenge_adjust(model, 10, Bool.False) }
    } else if cmd == "guess" or cmd == "answer" {
        if n == 1 {
            challenge_guess(model, model.game_pick)
        } else if n == 2 and challenge_valid_guess(challenge_word(words, 1)) {
            challenge_guess(model, challenge_parse(challenge_word(words, 1)))
        } else {
            challenge_bad_args(model, "guess <n> with n from 1 to 999999, or guess alone to commit the pick")
        }
    } else if cmd == "enter" or cmd == "go" {
        if n != 1 { challenge_bad_args(model, "guess") } else { challenge_guess(model, model.game_pick) }
    } else if n == 1 and challenge_is_number(cmd) {
        if challenge_valid_guess(cmd) {
            challenge_guess(model, challenge_parse(cmd))
        } else {
            challenge_bad_args(model, "a bare number from 1 to 999999")
        }
    } else if n == 0 {
        { ..model, ok: Bool.False, message: "Enter guess <n>, hint, score, or quit. Round ${model.game_level.to_str()}/8: ${challenge_prompt(model.game_level)}" }
    } else {
        { ..model, ok: Bool.False, message: "The tool is paused during round ${model.game_level.to_str()}/8 - use guess <n>, +, -, up, down, hint, score, or quit first." }
    }
}

challenge_is_cmd : Str -> Bool
challenge_is_cmd = |cmd| List.contains(["play", "start", "next", "again", "hint", "clue", "score", "quit", "stop", "+", "more", "up", "-", "less", "down", "guess", "answer", "enter", "go"], cmd)

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: a full winning campaign, a losing one, hint/quit/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 2"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 2", "hint"])
    restored = restore(snapshot(mid))
    restored.game_level == mid.game_level and restored.game_score == mid.game_score and restored.game_status == 1 and restored.game_hints == 1
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## Invalid guesses and stray words are rejected loudly, never as guess 0,
## and never consume a try or a hint.
expect {
    m = challenge_play(init(0), ["play", "guess abc", "guess x2", "guess 0", "guess 9999999", "guess 2 extra", "hint junk", "play junk"])
    m.game_status == 1 and m.game_level == 1 and m.game_tries == 3 and m.game_lives == 3 and m.game_hints == 0 and !m.ok
}
## One hint per round: the second is refused without another charge, and
## failing the round resets the hint for the retry.
expect {
    m = challenge_play(init(0), ["play", "hint", "hint"])
    r = challenge_play(m, ["guess 999999", "guess 999999", "guess 999999"])
    m.game_hints == 1 and !m.ok and r.game_lives == 2 and r.game_hints == 0 and r.game_tries == 3
}
## Escalation: round 5 allows only 2 tries, and DANGER shows exactly when
## the next wrong guess costs a life (not merely on the last life).
expect {
    m = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80"])
    d = challenge_play(init(0), ["play", "guess 999999", "guess 999999"])
    last_life = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 6)))
    m.game_level == 5 and m.game_tries == 2 and Str.contains(view(d), "DANGER") and last_life.game_lives == 1 and last_life.game_tries == 3 and !Str.contains(view(last_life), "DANGER")
}
## next restarts from both endings; the pick clamps instead of running
## past the snapshot range, and a clamped mid-game state round-trips.
expect {
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    again_w = challenge_play(won, ["next"])
    again_l = challenge_play(lost, ["next"])
    clamped = challenge_play(init(0), ["play", "guess 999999", "up", "up"])
    restored = restore(snapshot(clamped))
    again_w.game_status == 1 and again_w.game_level == 1 and again_w.game_score == 0 and again_l.game_status == 1 and again_l.game_lives == 3 and clamped.game_pick == 999999 and restored.game_status == 1 and restored.game_pick == 999999 and persistence_hint(clamped) == "auto_saved"
}
## Legacy snapshot (no game field) restores the tool idle; an inconsistent
## game field is dropped to idle without losing the tool either.
expect {
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[]}")
    bogus = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"0 9999 0 0 1 0 0 1\"}")
    legacy.game_status == 0 and legacy.req.url == "https://example.com" and bogus.game_status == 0 and bogus.game_score == 0 and bogus.req.url == "https://example.com"
}

challenge_state_text : Model -> Str
challenge_state_text = |m| "${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()}"

challenge_apply_state : Model, Str -> Model
challenge_apply_state = |m, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    level = challenge_parse(challenge_word(words, 0))
    score = challenge_parse(challenge_word(words, 1))
    lives = challenge_parse(challenge_word(words, 2))
    tries = challenge_parse(challenge_word(words, 3))
    status = challenge_parse(challenge_word(words, 4))
    hints = challenge_parse(challenge_word(words, 5))
    streak = challenge_parse(challenge_word(words, 6))
    pick = challenge_parse(challenge_word(words, 7))
    ## Legacy snapshots carry no game field at all (text == ""), and older
    ## challenge snapshots may hold 3 tries or several hints in a late
    ## round; both restore. Anything internally inconsistent (a live
    ## round 0, a win before round 8, a loss with lives left, non-numeric
    ## fields parsing down to 0) falls back to idle, keeping the tool.
    numeric = List.all(words, |w| challenge_is_number(w))
    consistent = (status == 0 and level == 0 and score == 0 and lives == 3 and tries == 3 and hints == 0 and streak == 0 and pick == 1) or (status == 1 and level >= 1 and level <= 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak < level) or (status == 2 and level == 8 and score >= 1 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak >= 1 and streak <= 8) or (status == 3 and level >= 1 and level <= 8 and lives == 0 and tries == 0 and streak == 0)
    if List.len(words) == 8 and numeric and consistent and score <= 100000 and hints <= 99 and pick >= 1 and pick <= 1000000 {
        { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: tries, game_status: status, game_hints: hints, game_streak: streak, game_pick: pick }
    } else {
        m
    }
}
