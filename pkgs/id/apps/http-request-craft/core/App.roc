import lib.RocText
import kit.Panel
import graph.Graph
import lib.RocJson
import lib.Line
import graph.Backup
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
    game_seed : U64,
    game_cycle : U64,
    game_debt : U64,
}

title : Str
title = "HTTP Request Craft"

app_id : Str
app_id = "http-request-craft"

help_text : Str
help_text = "Commands: method <GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS>, url <url>, param <k> <v>, del-param <k>, header <Name> <Value>, del-header <Name>, auth bearer <tok> | auth basic <user> | auth clear, body <raw>, show, validate, lint, curl, httpie, fetch, save/load/unsave <name>, presets/collection, history, pin, unpin, clear, example, reset, help. Challenge: play starts 8 rounds (seed varies the questions; winning escalates the next campaign, losing retries it); guess <n> or a bare number answers, + / - / up / down move the pick and guess commits it, hint once per round adds 15 debt (cap 30, paid from the next correct award; debt survives losing a life, quitting, reset, and snapshots), score shows SCORE/GRADE (S-F), quit abandons a live campaign as a loss, next starts after a win (escalated) or loss (same campaign retried). The tool and reset are paused during a live round. Junk or wrong-arity input is an ERROR and changes nothing."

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
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

init : U64 -> Model
init = |seed| {
    req: empty_req,
    presets: [],
    history: [],
    rev: 0,
    pinned: Bool.False,
    result: [],
    message: help_text,
    ok: Bool.True,
    game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_seed: seed, game_cycle: 0, game_debt: 0,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
## challenge_finish already puts challenge_lines in result; appending
## them again would print the GOAL/DANGER/Buttons block twice on the
## text surfaces, so only append when result is tool output.
panel = |model| {
    game_lines = challenge_lines(model)
    lines = if model.result == game_lines { model.result } else { List.concat(model.result, game_lines) }
    { app_id, title, lines, message: model.message, ok: model.ok }
}

layout : Model, U64, U64 -> Str
## Button labels are verbatim commands, state-aware so every declared
## button is valid right now: the default-controls deck, the auto text
## box, and the Quake terminal all drive the identical parser. The
## +/-/up/down row makes the pick (and therefore a button-only win)
## reachable; guess commits the pick. No example/tool button is offered
## while a round is live (the tool oracle is paused then).
layout = |model, _w, _h| if model.game_status == 1 {
    hint_btn = if model.game_hints == 0 and model.game_debt < 30 { [{ id: "hint", action: "hint", label: "hint" }] } else { [] }
    Panel.with_actions(panel(model), "guess", List.concat([
        { id: "plus", action: "+", label: "+" },
        { id: "minus", action: "-", label: "-" },
        { id: "up", action: "up", label: "up" },
        { id: "down", action: "down", label: "down" },
    ], List.concat(hint_btn, [
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])))
} else if model.game_status == 0 {
    Panel.with_actions(panel(model), "example", [
        { id: "play", action: "play", label: "play" },
        { id: "score", action: "score", label: "score" },
        { id: "help", action: "help", label: "help" },
    ])
} else {
    Panel.with_actions(panel(model), "next", [
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
}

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
fail = |model, msg| { ..model, ok: Bool.False, message: "ERROR: ${msg}" }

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
        fail(model, "Command exceeds 4096 UTF-8 bytes (no try used).")
    } else {
        spaced = Str.from_utf8_lossy(List.map(Str.to_utf8(raw), |b| if b == 9 or b == 13 { 32 } else { b }))
        words = List.keep_if(Str.split_on(spaced, " "), |w| w != "")
        first = List.first(words) ?? ""
        cmd = challenge_normalize_cmd(Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(first))))
        n = List.len(words)
        if (cmd == "reset" or cmd == "help" or cmd == "?") and n != 1 {
            { ..model, ok: Bool.False, message: "ERROR: Usage: ${cmd} (no try used)." }
        } else if cmd == "reset" and model.game_status == 1 {
            { ..model, ok: Bool.False, message: "ERROR: Reset is paused during round ${model.game_level.to_str()}/8 - guess, hint, score, or quit (abandoning records a loss) first." }
        } else if challenge_is_cmd(cmd) or challenge_is_number(cmd) or (model.game_status == 1 and cmd != "reset" and cmd != "help" and cmd != "?") {
            challenge_route(model, List.map_with_index(words, |w, i| if i == 0 { cmd } else { w }))
        } else {
            ## A bracketed button token ([example], [help]) drives the
            ## same tool command as its verbatim label.
            raw_tool = if cmd == Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(first))) { raw } else { Str.join_with(List.map_with_index(words, |w, i| if i == 0 { cmd } else { w }), " ") }
            result = update_tool(model, pid, raw_tool)
            if cmd == "reset" {
                ## Reset clears the workspace but preserves the game setup
                ## (seed, escalation cycle, and unpaid hint debt), so it
                ## cannot farm an easier campaign, dodge a win's
                ## escalation, or erase hint debt.
                { ..init(model.game_seed), game_cycle: model.game_cycle, game_lives: challenge_lives_for(model.game_cycle), game_tries: challenge_tries_for(1, model.game_cycle), game_debt: model.game_debt }
            } else {
                { ..result, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_seed: model.game_seed, game_cycle: model.game_cycle, game_debt: model.game_debt }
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
        } else if !List.is_empty(trim_bytes(first.rest)) and List.contains(["help", "?", "reset", "example", "show", "validate", "lint", "curl", "httpie", "fetch", "clear", "presets", "collection", "history", "pin", "unpin"], cmd) {
            ## Wrong arity is junk: loud ERROR, zero state change (no
            ## rev/history/result mutation), like every other rejection.
            keep_out(fail(model, "Usage: ${cmd} (no arguments)."))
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
    if !List.is_empty(trim_bytes(w.rest)) {
        keep_out(fail(model, "Usage: method <GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS>"))
    } else if !is_allowed_method(m) {
        keep_out(fail(model, "Invalid HTTP method '${w.word}'. Allowed: GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS."))
    } else {
        req = { ..model.req, method: m }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Set method to ${m}." })
    }
}

cmd_url : Model, List(U8), Str -> StepOut
cmd_url = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    u = w.word
    uinfo = parse_url_info(u)
    if !List.is_empty(trim_bytes(w.rest)) {
        keep_out(fail(model, "Usage: url <url>"))
    } else if !uinfo.valid {
        keep_out(fail(model, "Invalid URL: ${uinfo.err}"))
    } else {
        req = { ..model.req, url: u }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Set URL to ${u}." })
    }
}

cmd_param : Model, List(U8), Str -> StepOut
cmd_param = |model, rest, raw_cmd| {
    w = split_first_word(rest)
    if w.word == "" or List.is_empty(trim_bytes(w.rest)) {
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
    if w.word == "" or !List.is_empty(trim_bytes(w.rest)) {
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
    if w.word == "" or List.is_empty(trim_bytes(w.rest)) {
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
    if w.word == "" or !List.is_empty(trim_bytes(w.rest)) {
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
    if kind == "clear" and List.is_empty(trim_bytes(w.rest)) {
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
        user_split = split_first_word(w.rest)
        user = user_split.word
        if user == "" or !List.is_empty(trim_bytes(user_split.rest)) {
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
    if List.is_empty(trim_bytes(rest)) {
        keep_out(fail(model, "Usage: body <raw>"))
    } else {
        req = { ..model.req, body: body_str }
        show_out({ ..model, req, rev: model.rev + 1, history: push_hist(model.history, raw_cmd), ok: Bool.True, message: "Updated request body." })
    }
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
    if w.word == "" or !is_valid_name(w.word) or !List.is_empty(trim_bytes(w.rest)) {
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
    if w.word == "" or !List.is_empty(trim_bytes(w.rest)) {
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
    if w.word == "" or !List.is_empty(trim_bytes(w.rest)) {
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
    } else if model.rev > 0 or model.game_status != 0 or model.game_seed != 0 or model.game_cycle != 0 or model.game_debt != 0 or !List.is_empty(model.presets) or model.req.url != "" {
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
    if model.game_status == 0 and model.game_seed == 0 and model.game_cycle == 0 and model.game_debt == 0 and model.rev == 0 and !model.pinned and List.is_empty(model.presets) and model.req.url == "" and model.req.body == "" {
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
                                                                        game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_seed: 0, game_cycle: 0, game_debt: 0,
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

## Unit & Property Tests (55 expects, tool + challenge)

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

## --- Challenge mode (lane UK tranche DG; hardened lane XO tranche GK) ----
## Eight escalating rounds over this tool's own subject matter. Guess the
## exact whole-number answer: three tries a round (two from round 5, and
## in every round once the campaign has escalated twice), lives shrink
## as won campaigns escalate, one hint a round adds debt that survives
## losing a life, streaks and surviving lives raise the award. The seed
## (plus escalation cycle) varies the questions; variant 0 is the legacy
## question set, so legacy snapshots continue the round they saved.
## Status: 0 idle, 1 playing, 2 won, 3 lost/abandoned. Unpaid hint debt
## survives losing, quitting, next/play, reset, and snapshots; only a
## correct award pays it. On a win the cycle
## increments immediately, so quit/reset/play cannot dodge escalation;
## on a loss it does not, so next retries the same campaign. The tool
## (example included) and reset pause while a round is live. Invalid
## input is a loud ERROR and never consumes a try. A failed round never
## reveals its answer (the retry is the same question).
challenge_variant : Model -> U64
challenge_variant = |m| (m.game_seed % 4 + m.game_cycle % 4) % 4

challenge_lives_for : U64 -> U64
challenge_lives_for = |cycle| if cycle == 0 { 3 } else if cycle == 1 { 2 } else { 1 }

challenge_tries_for : U64, U64 -> U64
challenge_tries_for = |level, cycle| if level >= 5 or cycle >= 2 { 2 } else { 3 }

challenge_prompt : Model -> Str
challenge_prompt = |m| {
    k = challenge_variant(m)
    level = m.game_level
    if level == 1 {
        if k == 0 { "Status 204 No Content: which status class digit?" } else if k == 1 { "Status 301 Moved Permanently: which status class digit?" } else if k == 2 { "Status 404 Not Found: which status class digit?" } else { "Status 503 Service Unavailable: which status class digit?" }
    } else if level == 2 {
        "A request has ${(3 + k).to_str()} params, 4 headers and 1 auth entry: total items?"
    } else if level == 3 {
        if k == 0 { "Default port for https when the URL omits it?" } else { "An https endpoint uses the default https port plus ${(10 * k).to_str()}: which port?" }
    } else if level == 4 {
        if k == 0 { "Default port for plain http when the URL omits it?" } else { "A plain http endpoint uses the default http port plus ${(10 * k).to_str()}: which port?" }
    } else if level == 5 {
        "A ${(250 + 100 * k).to_str()}-byte body sent in 100-byte chunks: how many chunks?"
    } else if level == 6 {
        "A 503 is retried ${(3 + k).to_str()} times after the first attempt: total attempts?"
    } else if level == 7 {
        "The header cap is 64 and ${(17 + 5 * k).to_str()} are set: slots remaining?"
    } else if level == 8 {
        "Content-Length is 1024 and ${(640 + 64 * k).to_str()} bytes arrived: bytes still missing?"
    } else {
        "No round."
    }
}

challenge_answer : Model -> U64
challenge_answer = |m| {
    k = challenge_variant(m)
    level = m.game_level
    if level == 1 { 2 + k } else if level == 2 { 8 + k } else if level == 3 { 443 + 10 * k } else if level == 4 { 80 + 10 * k } else if level == 5 { 3 + k } else if level == 6 { 4 + k } else if level == 7 { 47 - 5 * k } else if level == 8 { 384 - 64 * k } else { 0 }
}

## Hints are qualitative only: no figures, so a hint cannot be averaged
## or read off as the exact answer.
challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "The class is the leading digit of the status code." } else if level == 2 { "Add every group of items together." } else if level == 3 { "Start from the standard TLS port, then apply any offset named in the question." } else if level == 4 { "Start from the original web port, then apply any offset named in the question." } else if level == 5 { "Round the division up: a part-filled chunk still counts." } else if level == 6 { "The first attempt counts as well as the retries." } else if level == 7 { "Subtract what is set from the cap." } else if level == 8 { "Subtract what arrived from the promised length." } else { "No hint." }

## S-F by score in every state, so a loss still earns its grade
## (D from 300, F below) and the provisional grade is the same scale.
challenge_grade : Model -> Str
challenge_grade = |m| if m.game_score >= 1800 { "S" } else if m.game_score >= 1400 { "A" } else if m.game_score >= 1000 { "B" } else if m.game_score >= 600 { "C" } else if m.game_score >= 300 { "D" } else { "F" }

challenge_buttons : Model -> Str
challenge_buttons = |m| if m.game_status == 1 {
    if m.game_hints == 0 and m.game_debt < 30 {
        "Buttons: [guess] [+] [-] [up] [down] [hint] [score] [quit] [help]"
    } else {
        "Buttons: [guess] [+] [-] [up] [down] [score] [quit] [help]"
    }
} else if m.game_status == 0 {
    "Buttons: [example] [play] [score] [help]"
} else {
    "Buttons: [next] [score] [quit] [help]"
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "SCORE: ${m.game_score.to_str()}  Round: ${m.game_level.to_str()}/8  Campaign: ${(m.game_cycle + 1).to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}  Hint: ${if m.game_hints >= 1 { "used" } else { "ready" }}  Debt: ${m.game_debt.to_str()}  GRADE: ${challenge_grade(m)}"
} else if m.game_status == 2 {
    "YOU WIN! SCORE: ${m.game_score.to_str()}  GRADE: ${challenge_grade(m)}. Type next for the escalated campaign."
} else if m.game_status == 3 {
    "GAME OVER. SCORE: ${m.game_score.to_str()}  GRADE: ${challenge_grade(m)}. Type next to retry this campaign."
} else {
    "No game running. Type play to start the 8-round challenge (campaign ${(m.game_cycle + 1).to_str()})."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    [
        "GOAL: clear 8 rounds with ${challenge_lives_for(m.game_cycle).to_str()} lives (rounds 5-8: only 2 tries). Guess the exact answer; hint adds debt; winning escalates the next campaign, losing retries it.",
        "DANGER: a wrong guess on the last try of a round costs a life; quit abandons a live campaign as a loss.",
        "SCORE: ${m.game_score.to_str()}  GRADE: ${challenge_grade(m)} (provisional, by score)  Debt: ${m.game_debt.to_str()}",
        challenge_buttons(m),
    ]
} else if m.game_status == 1 {
    danger = if m.game_tries == 1 and m.game_lives == 1 { "DANGER: last try on your last life - a wrong guess ends the campaign!" } else if m.game_tries == 1 { "DANGER: last try this round - a wrong guess costs a life!" } else { "DANGER: ${m.game_tries.to_str()} tries left this round; the tool and reset are paused until you finish or quit." }
    [
        "GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m)}",
        challenge_score_text(m),
        "Guess with guess <n> or a bare number; + / - / up / down move the pick, guess commits it; hint, score, quit also work.",
        danger,
        challenge_buttons(m),
    ]
} else {
    [
        "GOAL: campaign ${if m.game_status == 2 { "cleared - next runs the escalated campaign" } else { "lost - next retries this same campaign (a loss never escalates)" }}.",
        challenge_score_text(m),
        "DANGER: this campaign is finished and mints nothing - guess, hint and pick moves are refused.",
        "Type next to run ${if m.game_status == 2 { "the escalated campaign" } else { "this campaign again" }}, quit to return to the tool, or score to re-read the result.",
        challenge_buttons(m),
    ]
}

challenge_finish : Model -> Model
challenge_finish = |m| { ..m, result: challenge_lines(m) }

challenge_notice : Model, Str -> Model
challenge_notice = |m, msg| { ..m, ok: Bool.False, message: "ERROR: ${msg}" }

challenge_start : Model -> Model
challenge_start = |m| {
    started = { ..m, game_level: 1, game_score: 0, game_lives: challenge_lives_for(m.game_cycle), game_tries: challenge_tries_for(1, m.game_cycle), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Campaign ${(m.game_cycle + 1).to_str()}, round 1/8: ${challenge_prompt({ ..m, game_level: 1 })} Guess the exact whole number. ${challenge_lives_for(m.game_cycle).to_str()} lives; rounds 5-8 allow only 2 tries.${if m.game_debt > 0 { " Hint debt ${m.game_debt.to_str()} carried over." } else { "" }}" }
    challenge_finish(started)
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status == 0 {
    challenge_notice(m, "No game running. Type play to start the 8-round challenge.")
} else if m.game_status == 1 {
    ## Abandoning a live campaign records a loss at the current score;
    ## it does not wipe the campaign back to a fresh free start.
    challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.False, message: "Abandoned at round ${m.game_level.to_str()}/8 - recorded as a loss. SCORE: ${m.game_score.to_str()}  GRADE: ${challenge_grade(m)}. Type next to retry this campaign, or quit to return to the tool." })
} else {
    challenge_finish({ ..m, game_level: 0, game_score: 0, game_lives: challenge_lives_for(m.game_cycle), game_tries: challenge_tries_for(1, m.game_cycle), game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.True, message: "Returned to the tool. Type play for campaign ${(m.game_cycle + 1).to_str()}, or use the tool.${if m.game_debt > 0 { " Hint debt ${m.game_debt.to_str()} is still owed." } else { "" }}" })
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    challenge_notice(m, "No round live. Type play to start the challenge.")
} else if m.game_hints >= 1 {
    challenge_notice(m, "Hint already used this round (debt ${m.game_debt.to_str()}, no extra charge): ${challenge_hint(m.game_level)}")
} else if m.game_debt >= 30 {
    challenge_notice(m, "Hint debt is capped at 30 - answer a round correctly to pay it off before hinting again.")
} else {
    debt = m.game_debt + 15
    challenge_finish({ ..m, game_hints: 1, game_debt: debt, ok: Bool.True, message: "Hint (+15 debt, ${debt.to_str()} owed, paid from your next correct award; once per round): ${challenge_hint(m.game_level)}" })
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    challenge_notice(m, "No round live. Type play to start the challenge.")
} else {
    pick = if up { if m.game_pick + step > 999999 { 999999 } else { m.game_pick + step } } else if m.game_pick > step { m.game_pick - step } else { 1 }
    challenge_finish({ ..m, game_pick: pick, ok: Bool.True, message: "Pick: ${pick.to_str()}. Type guess to commit it, or + / - to move it." })
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        challenge_notice(m, "No round live. Type play to start the challenge, then guess <n>.")
    } else if guess == challenge_answer(m) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak
        paid = if award > m.game_debt { award - m.game_debt } else { 0 }
        if m.game_level >= 8 {
            bonus = 50 * m.game_lives
            score = m.game_score + paid + bonus
            won = { ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, game_pick: guess, game_debt: 0, game_cycle: m.game_cycle + 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points plus ${bonus.to_str()} for ${m.game_lives.to_str()} surviving ${if m.game_lives == 1 { "life" } else { "lives" }}. YOU WIN! SCORE: ${score.to_str()}  GRADE: ${challenge_grade({ ..m, game_score: score })}. Type next for the escalated campaign." }
            challenge_finish(won)
        } else {
            next_level = m.game_level + 1
            score = m.game_score + paid
            escalation = if next_level == 5 { " Escalation: only 2 tries a round from here." } else { "" }
            advanced = { ..m, game_level: next_level, game_score: score, game_tries: challenge_tries_for(next_level, m.game_cycle), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, game_debt: 0, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt({ ..m, game_level: next_level })}${escalation}" }
            challenge_finish(advanced)
        }
    } else {
        answer = challenge_answer(m)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            challenge_finish({ ..m, game_tries: tries, game_pick: guess, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} ${if tries == 1 { "try" } else { "tries" }} left this round." })
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            ## The answer is not revealed and hint debt is not forgiven:
            ## the retry faces the same question on the same terms.
            challenge_finish({ ..m, game_lives: lives, game_tries: challenge_tries_for(m.game_level, m.game_cycle), game_hints: 0, game_streak: 0, game_pick: 1, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction} - round failed. ${lives.to_str()} ${if lives == 1 { "life" } else { "lives" }} left; same round again: ${challenge_prompt(m)}" })
        } else {
            challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, game_pick: guess, ok: Bool.False, message: "${near}${guess.to_str()} is ${direction}. GAME OVER. SCORE: ${m.game_score.to_str()}  GRADE: ${challenge_grade(m)}. Type next to retry this campaign." })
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
challenge_bad_args = |model, usage| challenge_notice(model, "Usage: ${usage} (no try used).")

## Declared button tokens may be typed bracketed ([guess]) and in any
## case; both normalize to the verbatim command.
challenge_normalize_cmd : Str -> Str
challenge_normalize_cmd = |cmd| {
    bs = Str.to_utf8(cmd)
    n = List.len(bs)
    if n >= 3 {
        first_b = List.get(bs, 0) ?? 0
        last_b = List.get(bs, n - 1) ?? 0
        if (first_b == 91 and last_b == 93) or (first_b == 40 and last_b == 41) or (first_b == 60 and last_b == 62) {
            slice_str(bs, 1, n - 1)
        } else {
            cmd
        }
    } else {
        cmd
    }
}

challenge_looks_numeric : Str -> Bool
challenge_looks_numeric = |cmd| {
    bs = Str.to_utf8(cmd)
    first_b = List.get(bs, 0) ?? 0
    (first_b >= 48 and first_b <= 57) or first_b == 45 or first_b == 43
}

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| {
    cmd = challenge_word(words, 0)
    n = List.len(words)
    if cmd == "play" or cmd == "start" or cmd == "begin" or cmd == "again" {
        if n != 1 {
            challenge_bad_args(model, cmd)
        } else if model.game_status == 1 {
            challenge_notice(model, "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. ${cmd} starts after a win or loss.")
        } else {
            challenge_start(model)
        }
    } else if cmd == "next" or cmd == "retry" {
        if n != 1 {
            challenge_bad_args(model, cmd)
        } else if model.game_status == 1 {
            challenge_notice(model, "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. ${cmd} starts after a win or loss.")
        } else if model.game_status == 0 {
            challenge_notice(model, "No finished campaign to advance from. Type play to start.")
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
        challenge_notice(model, "Enter guess <n>, hint, score, or quit. Round ${model.game_level.to_str()}/8: ${challenge_prompt(model)}")
    } else if challenge_looks_numeric(cmd) {
        challenge_bad_args(model, "guess <n> with n from 1 to 999999")
    } else {
        challenge_notice(model, "The tool is paused during round ${model.game_level.to_str()}/8 - use guess <n>, +, -, up, down, hint, score, or quit first.")
    }
}

challenge_is_cmd : Str -> Bool
challenge_is_cmd = |cmd| List.contains(["play", "start", "begin", "next", "retry", "again", "hint", "clue", "score", "quit", "stop", "+", "more", "up", "-", "less", "down", "guess", "answer", "enter", "go"], cmd)

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: a full winning campaign, a losing one, hint/quit/snapshot.
## Perfect legacy campaign: awards 130+165+200+235+250+285+320+355 = 1940
## plus 150 for three surviving lives = 2090, grade S.
expect {
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    won.game_status == 2 and won.game_score == 2090 and won.game_cycle == 1 and Str.contains(challenge_score_text(won), "YOU WIN") and Str.contains(challenge_score_text(won), "GRADE: S")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    lost.game_status == 3 and lost.game_score == 0 and lost.game_cycle == 0 and Str.contains(challenge_score_text(lost), "GRADE: F")
}
expect {
    hinted = challenge_play(init(0), ["play", "hint"])
    hinted.game_hints == 1 and hinted.game_debt == 15 and hinted.game_score == 0
}
## Quit abandons a live campaign as a loss at the current score; quit
## from the finished screen returns to the tool.
expect {
    abandoned = challenge_play(init(0), ["play", "guess 2", "quit"])
    back = challenge_play(abandoned, ["quit"])
    abandoned.game_status == 3 and abandoned.game_score == 130 and abandoned.game_lives == 0 and back.game_status == 0
}
expect {
    mid = challenge_play(init(0), ["play", "guess 2", "hint"])
    restored = restore(snapshot(mid))
    restored.game_level == mid.game_level and restored.game_score == mid.game_score and restored.game_status == 1 and restored.game_hints == 1 and restored.game_debt == 15
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")

## Declared Buttons rows are state-aware and verbatim: idle offers the
## tool, live offers only round commands (no example oracle), finished
## offers next; GOAL/DANGER/grade are always on screen.
expect {
    idle = view(init(0))
    live = view(challenge_play(init(0), ["play"]))
    hinted = view(challenge_play(init(0), ["play", "hint"]))
    won = view(challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"]))
    Str.contains(idle, "Buttons: [example] [play] [score] [help]") and Str.contains(idle, "GOAL:") and Str.contains(idle, "DANGER:") and Str.contains(live, "Buttons: [guess] [+] [-] [up] [down] [hint] [score] [quit] [help]") and !Str.contains(live, "[example]") and Str.contains(hinted, "Buttons: [guess] [+] [-] [up] [down] [score] [quit] [help]") and Str.contains(won, "Buttons: [next] [score] [quit] [help]") and Str.contains(won, "GRADE: S")
}
## Case- and bracket-insensitive aliases drive the same commands.
expect {
    m = challenge_play(init(0), ["[PLAY]", "HINT", "Guess 2"])
    m.game_level == 2 and m.game_score == 115 and m.game_debt == 0
}
## Invalid guesses and stray words are ERROR rejections, never guess 0,
## and never consume a try or a hint.
expect {
    m = challenge_play(init(0), ["play", "guess abc", "guess x2", "guess 0", "guess 9999999", "guess 2 extra", "hint junk", "play junk", "-5", ""])
    m.game_status == 1 and m.game_level == 1 and m.game_tries == 3 and m.game_lives == 3 and m.game_hints == 0 and !m.ok and Str.starts_with(m.message, "ERROR:")
}
## One hint per round, debt capped and never forgiven: failing the round
## keeps the debt, a second unpaid hint reaches the cap, a third is
## refused, and answering correctly pays the debt off the award.
expect {
    m = challenge_play(init(0), ["play", "hint", "hint"])
    r = challenge_play(m, ["guess 999999", "guess 999999", "guess 999999"])
    capped = challenge_play(r, ["hint", "guess 999999", "guess 999999", "guess 999999", "hint"])
    paid = challenge_play(capped, ["guess 2"])
    m.game_hints == 1 and m.game_debt == 15 and !m.ok and r.game_lives == 2 and r.game_hints == 0 and r.game_debt == 15 and capped.game_debt == 30 and capped.game_hints == 0 and !capped.ok and Str.starts_with(capped.message, "ERROR:") and paid.game_level == 2 and paid.game_score == 100 and paid.game_debt == 0
}
## A failed round never reveals its answer: the retry is the same
## question, so the reveal would be a free correct guess.
expect {
    m = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 999999", "guess 999999", "guess 999999"])
    m.game_level == 3 and m.game_lives == 2 and !Str.contains(m.message, "443") and !Str.contains(m.message, "answer was")
}
## Escalation: round 5 allows only 2 tries, and DANGER shows exactly when
## the next wrong guess costs a life (not merely on the last life).
expect {
    m = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80"])
    d = challenge_play(init(0), ["play", "guess 999999", "guess 999999"])
    last_life = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 6)))
    m.game_level == 5 and m.game_tries == 2 and Str.contains(view(d), "DANGER: last try") and last_life.game_lives == 1 and last_life.game_tries == 3 and !Str.contains(view(last_life), "DANGER: last try")
}
## Only a win escalates: next after a win starts campaign 2 with two
## lives and shifted questions; next after a loss retries campaign 1.
## The pick clamps instead of running past the snapshot range.
expect {
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    again_w = challenge_play(won, ["next"])
    again_l = challenge_play(lost, ["next"])
    clamped = challenge_play(init(0), ["play", "guess 999999", "up", "up"])
    restored = restore(snapshot(clamped))
    again_w.game_status == 1 and again_w.game_level == 1 and again_w.game_score == 0 and again_w.game_lives == 2 and again_w.game_cycle == 1 and Str.contains(view(again_w), "301") and again_l.game_status == 1 and again_l.game_lives == 3 and again_l.game_cycle == 0 and clamped.game_pick == 999999 and restored.game_status == 1 and restored.game_pick == 999999 and persistence_hint(clamped) == "auto_saved"
}
## The seed varies the questions and survives snapshots; seed 1 opens
## with the 301 question (answer 3), seed 0 with 204 (answer 2).
expect {
    seeded = challenge_play(init(1), ["play"])
    advanced = challenge_play(seeded, ["guess 3"])
    restored = restore(snapshot(seeded))
    Str.contains(view(seeded), "301") and advanced.game_level == 2 and restored.game_seed == 1 and restored.game_status == 1
}
## The tool oracle and reset are paused live; reset afterwards preserves
## the seed and the escalated cycle instead of farming campaign 1.
expect {
    live = challenge_play(init(0), ["play", "guess 2"])
    ex = challenge_play(live, ["example"])
    rs = challenge_play(live, ["reset"])
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    reset_won = challenge_play(won, ["reset"])
    ex.game_level == 2 and ex.req.url == "" and !ex.ok and Str.starts_with(ex.message, "ERROR:") and rs.game_status == 1 and rs.game_score == 130 and !rs.ok and reset_won.game_status == 0 and reset_won.game_cycle == 1 and reset_won.game_lives == 2
}
## Finished campaigns mint nothing: guess, hint and pick moves after a
## win are ERROR rejections at the final score.
expect {
    won = challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"])
    poked = challenge_play(won, ["guess 2", "hint", "+", "999999"])
    poked.game_status == 2 and poked.game_score == 2090 and !poked.ok and Str.starts_with(poked.message, "ERROR:")
}
## Legacy snapshot (no game field) restores the tool idle; an inconsistent
## game field is dropped to idle without losing the tool either.
expect {
    legacy = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[]}")
    bogus = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"0 9999 0 0 1 0 0 1\"}")
    legacy.game_status == 0 and legacy.req.url == "https://example.com" and bogus.game_status == 0 and bogus.game_score == 0 and bogus.req.url == "https://example.com"
}
## Legacy eight-field game snapshots restore (a legacy win normalizes to
## the escalated cycle, a legacy hint becomes debt); forged fields clamp
## to reachable, earnable states instead of minting score or hints.
expect {
    legacy_won = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"8 2090 3 2 2 0 8 384\"}")
    legacy_hint = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"2 130 3 3 1 1 1 1\"}")
    forged = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"1 99999 99 99 1 99 99 1000000 1 0 999\"}")
    legacy_won.game_status == 2 and legacy_won.game_cycle == 1 and challenge_play(legacy_won, ["next"]).game_lives == 2 and legacy_hint.game_status == 1 and legacy_hint.game_debt == 15 and forged.game_status == 1 and forged.game_score == 0 and forged.game_lives == 3 and forged.game_tries == 3 and forged.game_hints == 1 and forged.game_streak == 0 and forged.game_pick == 999999 and forged.game_seed == 1 and forged.game_debt == 30
}

## Button labels alone play to completion both ways: the pick row
## (+/-/up/down) reaches every answer and guess commits it; pressing
## guess alone burns every try and life to a loss.
expect {
    win_cmds = List.concat(["play", "+", "guess"], List.concat(List.repeat("+", 7), List.concat(["guess"], List.concat(List.repeat("up", 44), List.concat(["+", "+", "guess"], List.concat(List.repeat("up", 8), List.concat(["-", "guess", "+", "+", "guess", "+", "+", "+", "guess"], List.concat(List.repeat("up", 4), List.concat(List.repeat("+", 6), List.concat(["guess"], List.concat(List.repeat("up", 38), ["+", "+", "+", "guess"])))))))))))
    won = challenge_play(init(0), win_cmds)
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 9)))
    won.game_status == 2 and won.game_score == 2090 and lost.game_status == 3 and lost.game_score == 0
}
## Junk and wrong-arity input is a loud ERROR with zero state change:
## no rev/history/result/game-field movement, in the tool or live.
expect {
    idle0 = update(init(0), 1, "example")
    idle_junk = challenge_play(idle0, ["show extra", "method GET extra", "param onlykey", "frobnicate"])
    live0 = challenge_play(init(0), ["play", "hint"])
    live_junk = challenge_play(live0, ["guess abc", "hint extra", "example", "reset now"])
    idle_junk.rev == idle0.rev and idle_junk.history == idle0.history and idle_junk.result == idle0.result and idle_junk.req == idle0.req and Str.starts_with(idle_junk.message, "ERROR:") and live_junk.game_level == 1 and live_junk.game_tries == 3 and live_junk.game_lives == 3 and live_junk.game_debt == 15 and live_junk.result == live0.result and Str.starts_with(live_junk.message, "ERROR:")
}
## Hint debt is never erased by quit, next, reset, or a snapshot; only
## the next correct award pays it.
expect {
    abandoned = challenge_play(init(0), ["play", "hint", "quit"])
    retried = challenge_play(abandoned, ["next"])
    idle_debt = challenge_play(retried, ["quit", "quit"])
    reset_debt = challenge_play(idle_debt, ["reset"])
    restored = restore(snapshot(reset_debt))
    paid = challenge_play(restored, ["play", "guess 2"])
    abandoned.game_status == 3 and abandoned.game_debt == 15 and retried.game_status == 1 and retried.game_debt == 15 and idle_debt.game_status == 0 and idle_debt.game_debt == 15 and reset_debt.game_debt == 15 and restored.game_debt == 15 and paid.game_level == 2 and paid.game_score == 115 and paid.game_debt == 0
}

## A failed round can leave the campaign on a later level with a zero
## streak. That reachable state must survive the byte-identical snapshot
## oracle used by the staged catalog.
expect {
    failed_level_two = challenge_play(init(0), ["play", "guess 2", "guess 999999", "guess 999999", "guess 999999"])
    failed_level_two.game_status == 1
    and failed_level_two.game_level == 2
    and failed_level_two.game_streak == 0
    and snapshot(restore(snapshot(failed_level_two))) == snapshot(failed_level_two)
}
## Grades run S-F and a loss keeps its grade: scoreless is F, a
## 495-point loss is D.
expect {
    scoreless = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    scored = challenge_play(init(0), List.concat(["play", "guess 2", "guess 8", "guess 443"], List.repeat("guess 999999", 9)))
    scoreless.game_status == 3 and Str.contains(challenge_score_text(scoreless), "GRADE: F") and scored.game_status == 3 and scored.game_score == 495 and Str.contains(challenge_score_text(scored), "GRADE: D")
}
## GOAL/DANGER/SCORE/GRADE labels are on screen in every state, and the
## text surface prints exactly one Buttons row.
expect {
    idle = view(init(0))
    live_m = challenge_play(init(0), ["play"])
    live = view(live_m)
    won = view(challenge_play(init(0), ["play", "guess 2", "guess 8", "guess 443", "guess 80", "guess 3", "guess 4", "guess 47", "guess 384"]))
    lost = view(challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))))
    labels = |v| Str.contains(v, "GOAL") and Str.contains(v, "DANGER:") and Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:")
    labels(idle) and labels(live) and labels(won) and labels(lost) and List.len(Str.split_on(stdio_view(live_m), "Buttons:")) == 2
}
## Forged snapshots clamp to jointly earnable states (a short streak
## caps both score and lives, debt rounds up to a real 15/30 step),
## and a full-width host seed round-trips exactly instead of dropping
## the game.
expect {
    forged = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"http-request-craft\",\"rev\":1,\"pinned\":false,\"req\":{\"method\":\"GET\",\"url\":\"https://example.com\",\"params\":[],\"headers\":[],\"auth_kind\":\"none\",\"auth_val\":\"\",\"body\":\"\"},\"presets\":[],\"history\":[],\"game\":\"8 1585 3 2 1 0 0 1 0 0 7\"}")
    seeded = challenge_play(init(18446744073709551615), ["play"])
    restored = restore(snapshot(seeded))
    advanced = challenge_play(restored, ["guess 5"])
    forged.game_status == 1 and forged.game_streak == 1 and forged.game_score == 1435 and forged.game_lives == 2 and forged.game_debt == 15 and restored.game_seed == 18446744073709551615 and restored.game_status == 1 and advanced.game_level == 2
}

## Additive snapshot fields: seed, cycle and debt ride after the legacy
## eight, which keep their order and meaning.
challenge_state_text : Model -> Str
challenge_state_text = |m| "${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.game_seed.to_str()} ${m.game_cycle.to_str()} ${m.game_debt.to_str()}"

## Best earnable score on entering each round (perfect play, no debt);
## a live or lost score above this was never earned.
challenge_score_cap : U64 -> U64
challenge_score_cap = |level| if level <= 1 { 0 } else if level == 2 { 130 } else if level == 3 { 295 } else if level == 4 { 495 } else if level == 5 { 730 } else if level == 6 { 980 } else if level == 7 { 1265 } else { 1585 }

challenge_clamp : U64, U64, U64 -> U64
challenge_clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

## Real debt is only ever 0, 15, or 30; a forged in-between value
## rounds up to the next real step instead of discounting a hint.
challenge_debt_normalize : U64 -> U64
challenge_debt_normalize = |d| if d == 0 { 0 } else if d <= 15 { 15 } else { 30 }

## The host seed is a full U64 and must round-trip exactly; anything
## wider than U64 was never reachable and rejects the game field.
challenge_parse_seed : Str -> Try(U64, [Bad])
challenge_parse_seed = |text| {
    bs = Str.to_utf8(text)
    if List.is_empty(bs) or List.len(bs) > 20 {
        Err(Bad)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(_) => Err(Bad)
            Ok(v) =>
                if b < 48 or b > 57 {
                    Err(Bad)
                } else {
                    digit = U8.to_u64(b - 48)
                    if v > (18446744073709551615 - digit) / 10 {
                        Err(Bad)
                    } else {
                        Ok(v * 10 + digit)
                    }
                }
        })
    }
}

challenge_apply_state : Model, Str -> Model
challenge_apply_state = |m, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    n = List.len(words)
    level = challenge_parse(challenge_word(words, 0))
    score = challenge_parse(challenge_word(words, 1))
    lives = challenge_parse(challenge_word(words, 2))
    tries = challenge_parse(challenge_word(words, 3))
    status = challenge_parse(challenge_word(words, 4))
    hints = challenge_parse(challenge_word(words, 5))
    streak = challenge_parse(challenge_word(words, 6))
    pick = challenge_parse(challenge_word(words, 7))
    ## Legacy snapshots carry no game field at all (text == "") or only
    ## the first eight fields; both restore, with a legacy hint becoming
    ## debt and a legacy win normalizing to the escalated cycle. The
    ## shape must be internally consistent (no live round 0, no win
    ## before round 8, no loss with lives left) or the game drops to
    ## idle, keeping the tool. Numeric fields clamp to jointly
    ## reachable, earnable states: entering round L>1 starts with a
    ## streak of at least 1, but a failed replay resets it to 0 while
    ## keeping that round and losing a life. A zero streak is accepted
    ## only when the saved lives show that loss; otherwise it clamps to
    ## the reachable minimum. A streak short of perfect means a round
    ## was failed, so at least one life is gone and the streak bonuses in
    ## the score cap shrink by
    ## 25*streak*(rounds-since-reset); escalated cycles (2 tries from
    ## round 1) cap lower still; scores are multiples of 5; debt is a
    ## real 0/15/30 step and survives idle. A short streak with only
    ## one life in the campaign is impossible (the failure would have
    ## ended it) and drops the game to idle.
    legacy = n == 8
    seed_result = if legacy { Ok(0) } else { challenge_parse_seed(challenge_word(words, 8)) }
    seed = match seed_result { Ok(v) => v Err(_) => 0 }
    seed_ok = match seed_result { Ok(_) => Bool.True Err(_) => Bool.False }
    raw_cycle = if legacy { 0 } else { challenge_clamp(challenge_parse(challenge_word(words, 9)), 0, 99) }
    cycle = if status == 2 and raw_cycle == 0 { 1 } else { raw_cycle }
    prev_cycle = if cycle == 0 { 0 } else { cycle - 1 }
    raw_debt = if legacy { if hints >= 1 { 15 } else { 0 } } else { challenge_parse(challenge_word(words, 10)) }
    numeric = List.all(words, |w| challenge_is_number(w))
    small_fields = (List.fold(words, { i: 0, ok: Bool.True }, |acc, w| { i: acc.i + 1, ok: acc.ok and (acc.i == 8 or List.len(Str.to_utf8(w)) <= 9) })).ok
    shape_ok = (status == 0 and level == 0 and score == 0 and hints == 0 and streak == 0 and pick == 1) or (status == 1 and level >= 1 and level <= 8) or (status == 2 and level == 8) or (status == 3 and level >= 1 and level <= 8 and lives == 0 and tries == 0 and streak == 0)
    clamped_hints = challenge_clamp(hints, 0, 1)
    streak_floor = if status == 1 and level > 1 and lives < challenge_lives_for(cycle) { 0 } else { 1 }
    clamped_streak = if status == 1 { if level <= 1 { 0 } else { challenge_clamp(streak, streak_floor, level - 1) } } else if status == 2 { challenge_clamp(streak, 1, 8) } else { 0 }
    streak_short = (status == 1 and level > 1 and clamped_streak < level - 1) or (status == 2 and clamped_streak < 8)
    base_lives = if status == 2 { challenge_lives_for(prev_cycle) } else { challenge_lives_for(cycle) }
    lives_cap = if streak_short and base_lives > 1 { base_lives - 1 } else { base_lives }
    consistent = !(streak_short and base_lives <= 1)
    clamped_lives = if status == 0 { challenge_lives_for(cycle) } else if status == 3 { 0 } else { challenge_clamp(lives, 1, lives_cap) }
    clamped_tries = if status == 0 { challenge_tries_for(1, cycle) } else if status == 3 { 0 } else if status == 2 { challenge_clamp(tries, 1, challenge_tries_for(8, prev_cycle)) } else { challenge_clamp(tries, 1, challenge_tries_for(level, cycle)) }
    campaign_cycle = if status == 2 { prev_cycle } else { cycle }
    tries_penalty = if campaign_cycle >= 2 and level > 1 { 20 * (if level - 1 > 4 { 4 } else { level - 1 }) } else { 0 }
    base_cap = if status == 2 { (if campaign_cycle >= 2 { 1860 } else { 1940 }) + 50 * clamped_lives } else { challenge_score_cap(level) - tries_penalty }
    streak_deficit = if status == 2 { 25 * clamped_streak * (8 - clamped_streak) } else if status == 1 and level > 1 and clamped_streak < level - 1 { 25 * clamped_streak * (level - 1 - clamped_streak) } else { 0 }
    score_cap = if base_cap > streak_deficit { base_cap - streak_deficit } else { 0 }
    clamped_score_raw = if status == 2 { challenge_clamp(score, 300, score_cap) } else { challenge_clamp(score, 0, score_cap) }
    clamped_score = (clamped_score_raw / 5) * 5
    debt = if status == 2 { 0 } else { challenge_debt_normalize(challenge_clamp(if clamped_hints == 1 and raw_debt == 0 and status != 0 { 15 } else { raw_debt }, 0, 30)) }
    if (n == 8 or n == 11) and numeric and small_fields and seed_ok and shape_ok and consistent {
        { ..m, game_level: level, game_score: clamped_score, game_lives: clamped_lives, game_tries: clamped_tries, game_status: status, game_hints: clamped_hints, game_streak: clamped_streak, game_pick: challenge_clamp(pick, 1, 999999), game_seed: seed, game_cycle: cycle, game_debt: debt }
    } else {
        m
    }
}
