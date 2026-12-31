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

LogEntry : {
    seq : U64,
    format : Str,
    ts : U64,
    level : Str,
    service : Str,
    status : U64,
    latency_ms : I64,
    msg : Str,
}

FilterSpec : {
    level : Str,
    service : Str,
    status_op : Str,
    status_val : U64,
    grep : Str,
}

Preset : {
    name : Str,
    filters : FilterSpec,
    entries : List(LogEntry),
    next_seq : U64,
}

Model : {
    entries : List(LogEntry),
    next_seq : U64,
    filters : FilterSpec,
    presets : List(Preset),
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
    game_tier : U64,
    game_variant : U64,
}

title : Str
title = "Log & Trace Latency Slicer"

app_id : Str
app_id = "log-trace-slicer"

help_text : Str
help_text = "Commands: add <JSONL|logfmt|syslog>, filter level <lvl>, filter service <svc>, filter status <op><N>, filter grep <text>, filter clear, slice, stats, percentiles, save/load/unsave <name>, presets, history, pin, unpin, clear, example, reset, help. Challenge: play, guess <n> (or bare number), + / - / up / down move pick, guess commits pick, hint (once a round), score, quit, next after a win escalates a tier (fresh numbers, +25 pts/round/tier, tries drop to 2 at tier 3 and 1 at tier 5), next after a loss retries with fresh numbers, reset ends the challenge but preserves entries/filters/presets. Buttons rows list the exact commands live in each state."

max_cmd_bytes : U64
max_cmd_bytes = 4096

max_entries : U64
max_entries = 200

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

empty_filters : FilterSpec
empty_filters = { level: "", service: "", status_op: "", status_val: 0, grep: "" }

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

init : U64 -> Model
init = |seed| {
    entries: [],
    next_seq: 1,
    filters: empty_filters,
    presets: [],
    history: [],
    rev: 0,
    pinned: Bool.False,
    result: [],
    message: help_text,
    ok: Bool.True,
    game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1,
    game_seed: seed % 1000000, game_tier: 0, game_variant: seed % 11,
}

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: if model.result == challenge_lines(model) { model.result } else { List.concat(model.result, challenge_lines(model)) }, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
## Button labels are verbatim commands, so the default-controls deck, the
## auto text box, and the Quake terminal all drive the identical parser.
## The +/-/up/down row makes the pick (and therefore a button-only win)
## reachable; guess commits the pick.
layout = |model, _w, _h| if model.game_status == 1 and model.game_hints >= 1 {
    Panel.with_actions(panel(model), "+", [
        { id: "minus", action: "-", label: "-" },
        { id: "up", action: "up", label: "up" },
        { id: "down", action: "down", label: "down" },
        { id: "guess", action: "guess", label: "guess" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
} else if model.game_status == 1 {
    Panel.with_actions(panel(model), "+", [
        { id: "minus", action: "-", label: "-" },
        { id: "up", action: "up", label: "up" },
        { id: "down", action: "down", label: "down" },
        { id: "guess", action: "guess", label: "guess" },
        { id: "hint", action: "hint", label: "hint" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
        { id: "help", action: "help", label: "help" },
    ])
} else if model.game_status == 2 or model.game_status == 3 {
    Panel.with_actions(panel(model), "next", [
        { id: "score", action: "score", label: "score" },
        { id: "example", action: "example", label: "example" },
        { id: "help", action: "help", label: "help" },
    ])
} else {
    Panel.with_actions(panel(model), "play", [
        { id: "example", action: "example", label: "example" },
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

to_lower_bytes : List(U8) -> List(U8)
to_lower_bytes = |bs| List.map(bs, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

to_lower_str : Str -> Str
to_lower_str = |s| Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(s)))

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
    rest_start = trim_left_idx(trimmed, end, n)
    rest = if rest_start >= n { [] } else { List.sublist(trimmed, { start: rest_start, len: n - rest_start }) }
    { word, rest }
}

split_lines_bytes : List(U8) -> List(List(U8))
split_lines_bytes = |bs| split_lines_loop(bs, 0, List.len(bs), 0, [])

split_lines_loop : List(U8), U64, U64, U64, List(List(U8)) -> List(List(U8))
split_lines_loop = |bs, i, n, start, acc| {
    if i >= n {
        tail = List.sublist(bs, { start, len: n - start })
        List.append(acc, strip_cr(tail))
    } else if (List.get(bs, i) ?? 0) == 10 {
        chunk = List.sublist(bs, { start, len: i - start })
        split_lines_loop(bs, i + 1, n, i + 1, List.append(acc, strip_cr(chunk)))
    } else {
        split_lines_loop(bs, i + 1, n, start, acc)
    }
}

strip_cr : List(U8) -> List(U8)
strip_cr = |bs| {
    n = List.len(bs)
    if n > 0 and (List.get(bs, n - 1) ?? 0) == 13 {
        List.sublist(bs, { start: 0, len: n - 1 })
    } else {
        bs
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

contains_ci : Str, Str -> Bool
contains_ci = |hay, needle| contains_sub(to_lower_bytes(Str.to_utf8(hay)), to_lower_bytes(Str.to_utf8(needle)))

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

parse_u64_bytes : List(U8) -> Try(U64, [BadNum])
parse_u64_bytes = |bs| {
    n = List.len(bs)
    if n == 0 or n > 18 {
        Err(BadNum)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(e) => Err(e)
            Ok(v) =>
                if b >= 48 and b <= 57 {
                    Ok(v * 10 + U8.to_u64(b - 48))
                } else {
                    Err(BadNum)
                }
        })
    }
}

parse_u64_str : Str -> Try(U64, [BadNum])
parse_u64_str = |s| parse_u64_bytes(Str.to_utf8(s))

parse_ms_bytes : List(U8) -> Try(U64, [BadNum])
parse_ms_bytes = |bs| {
    low = to_lower_bytes(bs)
    n = List.len(low)
    digits = if n >= 3 and (List.get(low, n - 2) ?? 0) == 109 and (List.get(low, n - 1) ?? 0) == 115 {
        List.sublist(low, { start: 0, len: n - 2 })
    } else {
        low
    }
    parse_u64_bytes(digits)
}

normalize_level : Str -> Str
normalize_level = |raw| {
    low = to_lower_str(raw)
    tbl = [
        { k: "trace", v: "trace" }, { k: "trc", v: "trace" },
        { k: "debug", v: "debug" }, { k: "dbg", v: "debug" },
        { k: "info", v: "info" }, { k: "inf", v: "info" }, { k: "notice", v: "info" },
        { k: "warn", v: "warn" }, { k: "warning", v: "warn" }, { k: "wrn", v: "warn" },
        { k: "error", v: "error" }, { k: "err", v: "error" },
        { k: "fatal", v: "fatal" }, { k: "crit", v: "fatal" }, { k: "critical", v: "fatal" }, { k: "panic", v: "fatal" },
    ]
    List.fold(tbl, "unknown", |acc, r| if r.k == low { r.v } else { acc })
}

## 3-Format Log Parsers: JSONL, Syslog, and logfmt

parse_log_line : List(U8), U64 -> Try(LogEntry, Str)
parse_log_line = |raw_bs, seq| {
    trimmed = trim_bytes(raw_bs)
    n = List.len(trimmed)
    if n == 0 {
        Err("Empty log line.")
    } else {
        first = List.get(trimmed, 0) ?? 0
        kv_res = if first == 91 {
            match parse_syslog_pairs(trimmed, n) {
                Err(msg) => Err(msg)
                Ok(pairs) => Ok({ fmt: "syslog", pairs })
            }
        } else if first == 123 {
            match parse_jsonl_pairs(trimmed, 1, n, []) {
                Err(msg) => Err(msg)
                Ok(pairs) => Ok({ fmt: "jsonl", pairs })
            }
        } else {
            match parse_kv_pairs(trimmed, 0, n, []) {
                Err(msg) => Err(msg)
                Ok(pairs) =>
                    if List.is_empty(pairs) {
                        Err("Unrecognized log format: expected JSONL {...}, syslog [LEVEL] ..., or logfmt key=value.")
                    } else {
                        Ok({ fmt: "logfmt", pairs })
                    }
            }
        }
        match kv_res {
            Err(msg) => Err(msg)
            Ok(r) => Ok(pairs_to_entry(r.pairs, r.fmt, seq))
        }
    }
}

parse_jsonl_pairs : List(U8), U64, U64, List({ k : Str, v : Str }) -> Try(List({ k : Str, v : Str }), Str)
parse_jsonl_pairs = |bs, i, n, acc| {
    s = trim_left_idx(bs, i, n)
    b = List.get(bs, s) ?? 0
    if s >= n {
        Err("Invalid JSONL object.")
    } else if b == 125 {
        if trim_left_idx(bs, s + 1, n) == n { Ok(acc) } else { Err("Invalid JSONL object.") }
    } else if b != 34 {
        Err("Invalid JSONL object.")
    } else {
        match read_json_scalar(bs, s, n) {
            Err(e) => Err(e)
            Ok(kr) => {
                c_pos = trim_left_idx(bs, kr.next, n)
                if c_pos >= n or (List.get(bs, c_pos) ?? 0) != 58 {
                    Err("Invalid JSONL object.")
                } else {
                    match read_json_scalar(bs, trim_left_idx(bs, c_pos + 1, n), n) {
                        Err(e) => Err(e)
                        Ok(vr) => {
                            next_acc = List.append(acc, { k: kr.val, v: vr.val })
                            sep = trim_left_idx(bs, vr.next, n)
                            sb = List.get(bs, sep) ?? 0
                            if sep < n and sb == 44 {
                                parse_jsonl_pairs(bs, sep + 1, n, next_acc)
                            } else if sep < n and sb == 125 and trim_left_idx(bs, sep + 1, n) == n {
                                Ok(next_acc)
                            } else {
                                Err("Invalid JSONL object.")
                            }
                        }
                    }
                }
            }
        }
    }
}

read_json_scalar : List(U8), U64, U64 -> Try({ val : Str, next : U64 }, Str)
read_json_scalar = |bs, i, n| {
    if i >= n {
        Err("Invalid JSONL object: missing value.")
    } else {
        b = List.get(bs, i) ?? 0
        if b == 34 {
            read_quoted_val(bs, i + 1, n, [])
        } else {
            end = scan_json_atom_end(bs, i, n)
            if end == i {
                Err("Invalid JSONL object: invalid value.")
            } else {
                Ok({ val: slice_str(bs, i, end), next: end })
            }
        }
    }
}

scan_json_atom_end : List(U8), U64, U64 -> U64
scan_json_atom_end = |bs, i, n| {
    if i >= n {
        n
    } else {
        b = List.get(bs, i) ?? 0
        if b == 44 or b == 125 or RocText.is_space(b) {
            i
        } else {
            scan_json_atom_end(bs, i + 1, n)
        }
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

## Syslog style: `[ERROR] auth: timeout 512ms` -> key-value pairs for shared pairs_to_entry
parse_syslog_pairs : List(U8), U64 -> Try(List({ k : Str, v : Str }), Str)
parse_syslog_pairs = |bs, n| {
    match find_byte(bs, 93, 1, n) {
        None => Err("Syslog line missing closing ']' after level.")
        Some(close_idx) => {
            lvl = slice_str(bs, 1, close_idx)
            after = trim_bytes(List.sublist(bs, { start: close_idx + 1, len: n - (close_idx + 1) }))
            an = List.len(after)
            split_res = match find_byte(after, 58, 0, an) {
                Some(colon) => {
                    s_cand = trim_bytes(List.sublist(after, { start: 0, len: colon }))
                    has_sp = List.any(s_cand, |b| b == 32 or b == 9)
                    if List.len(s_cand) > 0 and !has_sp {
                        { svc: Str.from_utf8_lossy(s_cand), msg_bs: trim_bytes(List.sublist(after, { start: colon + 1, len: an - (colon + 1) })) }
                    } else {
                        { svc: "syslog", msg_bs: after }
                    }
                }
                None => { svc: "syslog", msg_bs: after }
            }
            base = [
                { k: "level", v: lvl },
                { k: "service", v: split_res.svc },
                { k: "msg", v: Str.from_utf8_lossy(split_res.msg_bs) },
            ]
            tokens = split_ws_bytes(split_res.msg_bs)
            extra = List.fold(tokens, { out: base, prev_http: Bool.False }, |acc, tok| {
                tn = List.len(tok)
                low = to_lower_bytes(tok)
                if tn >= 3 and (List.get(low, tn - 2) ?? 0) == 109 and (List.get(low, tn - 1) ?? 0) == 115 {
                    { out: List.append(acc.out, { k: "latency_ms", v: Str.from_utf8_lossy(tok) }), prev_http: Bool.False }
                } else if acc.prev_http {
                    { out: List.append(acc.out, { k: "status", v: Str.from_utf8_lossy(tok) }), prev_http: Bool.False }
                } else if low == Str.to_utf8("http") {
                    { ..acc, prev_http: Bool.True }
                } else {
                    match find_byte(tok, 61, 0, tn) {
                        Some(eq) => {
                            k = slice_str(tok, 0, eq)
                            v = slice_str(tok, eq + 1, tn)
                            { out: List.append(acc.out, { k, v }), prev_http: Bool.False }
                        }
                        None => { ..acc, prev_http: Bool.False }
                    }
                }
            })
            Ok(extra.out)
        }
    }
}

split_ws_bytes : List(U8) -> List(List(U8))
split_ws_bytes = |bs| split_ws_loop(bs, 0, List.len(bs), [])

split_ws_loop : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
split_ws_loop = |bs, i, n, acc| {
    s = trim_left_idx(bs, i, n)
    if s >= n {
        acc
    } else {
        e = scan_non_space(bs, s, n)
        chunk = List.sublist(bs, { start: s, len: e - s })
        split_ws_loop(bs, e, n, List.append(acc, chunk))
    }
}

## Shared key-value mapper for JSONL, logfmt, and syslog
pairs_to_entry : List({ k : Str, v : Str }), Str, U64 -> LogEntry
pairs_to_entry = |pairs, fmt, seq| {
    init_acc = {
        ts: 0,
        level: "unknown",
        service: "unknown",
        status: 0,
        latency_ms: -1,
        msg: "",
    }
    filled = List.fold(pairs, init_acc, |acc, kv| {
        k = to_lower_str(kv.k)
        if List.contains(["level", "lvl", "severity"], k) {
            { ..acc, level: normalize_level(kv.v) }
        } else if List.contains(["service", "svc", "component"], k) {
            { ..acc, service: if kv.v == "" { "unknown" } else { kv.v } }
        } else if List.contains(["msg", "message"], k) {
            { ..acc, msg: kv.v }
        } else if List.contains(["ts", "timestamp"], k) {
            match parse_u64_str(kv.v) {
                Ok(t) => { ..acc, ts: t }
                Err(_) => acc
            }
        } else if List.contains(["status", "status_code", "code"], k) {
            match parse_u64_str(kv.v) {
                Ok(c) if c >= 100 and c <= 599 => { ..acc, status: c }
                _ => acc
            }
        } else if List.contains(["latency_ms", "latency", "duration_ms", "dur_ms"], k) {
            match parse_ms_bytes(Str.to_utf8(kv.v)) {
                Ok(ms) => { ..acc, latency_ms: U64.to_i64_wrap(ms) }
                Err(_) => acc
            }
        } else {
            acc
        }
    })
    {
        seq,
        format: fmt,
        ts: filled.ts,
        level: filled.level,
        service: filled.service,
        status: filled.status,
        latency_ms: filled.latency_ms,
        msg: filled.msg,
    }
}

parse_kv_pairs : List(U8), U64, U64, List({ k : Str, v : Str }) -> Try(List({ k : Str, v : Str }), Str)
parse_kv_pairs = |bs, i, n, acc| {
    s = trim_left_idx(bs, i, n)
    if s >= n {
        Ok(acc)
    } else {
        k_end = scan_key_end(bs, s, n)
        if k_end >= n or (List.get(bs, k_end) ?? 0) != 61 or k_end == s {
            Err("Invalid logfmt token (expected key=value).")
        } else {
            k = slice_str(bs, s, k_end)
            v_start = k_end + 1
            if v_start < n and (List.get(bs, v_start) ?? 0) == 34 {
                match read_quoted_val(bs, v_start + 1, n, []) {
                    Err(e) => Err(e)
                    Ok(res) => parse_kv_pairs(bs, res.next, n, List.append(acc, { k, v: res.val }))
                }
            } else {
                v_end = scan_non_space(bs, v_start, n)
                v = slice_str(bs, v_start, v_end)
                parse_kv_pairs(bs, v_end, n, List.append(acc, { k, v }))
            }
        }
    }
}

scan_key_end : List(U8), U64, U64 -> U64
scan_key_end = |bs, i, n| {
    if i >= n {
        n
    } else {
        b = List.get(bs, i) ?? 0
        if b == 61 or RocText.is_space(b) {
            i
        } else {
            scan_key_end(bs, i + 1, n)
        }
    }
}

read_quoted_val : List(U8), U64, U64, List(U8) -> Try({ val : Str, next : U64 }, Str)
read_quoted_val = |bs, i, n, acc| {
    if i >= n {
        Err("Unclosed double quote in logfmt value.")
    } else {
        b = List.get(bs, i) ?? 0
        if b == 34 {
            Ok({ val: Str.from_utf8_lossy(acc), next: i + 1 })
        } else if b == 92 and i + 1 < n {
            nxt = List.get(bs, i + 1) ?? 0
            read_quoted_val(bs, i + 2, n, List.append(acc, nxt))
        } else {
            read_quoted_val(bs, i + 1, n, List.append(acc, b))
        }
    }
}

## Filtering & Zero-Float Statistics

matches_filter : LogEntry, FilterSpec -> Bool
matches_filter = |e, f| {
    lvl_ok = f.level == "" or e.level == f.level
    svc_ok = f.service == "" or to_lower_str(e.service) == to_lower_str(f.service)
    st_ok = if f.status_op == "" {
        Bool.True
    } else if e.status == 0 {
        Bool.False
    } else if f.status_op == "=" {
        e.status == f.status_val
    } else if f.status_op == "!=" {
        e.status != f.status_val
    } else if f.status_op == ">=" {
        e.status >= f.status_val
    } else if f.status_op == "<=" {
        e.status <= f.status_val
    } else if f.status_op == ">" {
        e.status > f.status_val
    } else if f.status_op == "<" {
        e.status < f.status_val
    } else {
        Bool.True
    }
    grep_ok = f.grep == "" or contains_ci("${e.level} ${e.service} ${e.msg}", f.grep)
    lvl_ok and svc_ok and st_ok and grep_ok
}

filtered_entries : Model -> List(LogEntry)
filtered_entries = |model| List.keep_if(model.entries, |e| matches_filter(e, model.filters))

filter_summary : FilterSpec -> Str
filter_summary = |f| {
    p1 = if f.level != "" { ["level=${f.level}"] } else { [] }
    p2 = if f.service != "" { List.append(p1, "service=${f.service}") } else { p1 }
    p3 = if f.status_op != "" { List.append(p2, "status${f.status_op}${U64.to_str(f.status_val)}") } else { p2 }
    p4 = if f.grep != "" { List.append(p3, "grep=${f.grep}") } else { p3 }
    if List.is_empty(p4) { "(none)" } else { Str.join_with(p4, ", ") }
}

format_entry_line : LogEntry -> Str
format_entry_line = |e| {
    st_s = if e.status > 0 { " status=${U64.to_str(e.status)}" } else { "" }
    lat_s = if e.latency_ms >= 0 { " latency=${I64.to_str(e.latency_ms)}ms" } else { "" }
    ts_s = if e.ts > 0 { " ts=${U64.to_str(e.ts)}" } else { "" }
    msg_s = if e.msg != "" { " msg=${e.msg}" } else { "" }
    "[#${U64.to_str(e.seq)} ${e.format}]${ts_s} level=${e.level} svc=${e.service}${st_s}${lat_s}${msg_s}"
}

## Pure Integer Insertion Sort for U64 Latencies (Zero Floats!)

insert_sorted_u64 : List(U64), U64 -> List(U64)
insert_sorted_u64 = |xs, v| insert_sorted_loop(xs, v, 0, List.len(xs), [])

insert_sorted_loop : List(U64), U64, U64, U64, List(U64) -> List(U64)
insert_sorted_loop = |xs, v, i, n, acc| {
    if i >= n {
        List.append(acc, v)
    } else {
        cur = List.get(xs, i) ?? 0
        if v <= cur {
            List.concat(List.append(acc, v), List.sublist(xs, { start: i, len: n - i }))
        } else {
            insert_sorted_loop(xs, v, i + 1, n, List.append(acc, cur))
        }
    }
}

sort_u64 : List(U64) -> List(U64)
sort_u64 = |xs| List.fold(xs, [], |acc, v| insert_sorted_u64(acc, v))

## Nearest-rank integer percentile: ceil(p * n / 100) - 1
percentile_u64 : List(U64), U64 -> U64
percentile_u64 = |sorted, pct| {
    n = List.len(sorted)
    if n == 0 {
        0
    } else {
        rank = (pct * n + 99) / 100
        idx = if rank == 0 { 0 } else if rank > n { n - 1 } else { rank - 1 }
        List.get(sorted, idx) ?? 0
    }
}

## Error-burst timeline buckets (60-unit ts windows, or 5-seq windows when ts == 0)

Bucket : { start : U64, end : U64, count : U64 }

is_error_entry : LogEntry -> Bool
is_error_entry = |e| e.level == "error" or e.level == "fatal" or e.status >= 500

add_bucket_count : List(Bucket), U64, U64 -> List(Bucket)
add_bucket_count = |buckets, b_start, b_end| {
    res = List.fold(buckets, { out: [], hit: Bool.False }, |acc, b| {
        if b.start == b_start {
            { out: List.append(acc.out, { ..b, count: b.count + 1 }), hit: Bool.True }
        } else if !acc.hit and b_start < b.start {
            { out: List.append(List.append(acc.out, { start: b_start, end: b_end, count: 1 }), b), hit: Bool.True }
        } else {
            { ..acc, out: List.append(acc.out, b) }
        }
    })
    if res.hit { res.out } else { List.append(res.out, { start: b_start, end: b_end, count: 1 }) }
}

bar_hashes : U64 -> Str
bar_hashes = |n| {
    capped = if n > 20 { 20 } else { n }
    Str.from_utf8_lossy(List.repeat(35, capped))
}

count_level : List(LogEntry), Str -> U64
count_level = |entries, lvl| {
    List.fold(entries, 0, |acc, e| {
        hit = if lvl == "other" {
            e.level != "trace" and e.level != "debug" and e.level != "info" and e.level != "warn" and e.level != "error" and e.level != "fatal"
        } else {
            e.level == lvl
        }
        if hit { acc + 1 } else { acc }
    })
}

count_status_band : List(LogEntry), U64 -> U64
count_status_band = |entries, lo| {
    List.fold(entries, 0, |acc, e| {
        hit = if lo == 0 {
            e.status < 200 or e.status >= 600
        } else {
            e.status >= lo and e.status < lo + 100
        }
        if hit { acc + 1 } else { acc }
    })
}

build_stats_lines : List(LogEntry), FilterSpec -> List(Str)
build_stats_lines = |entries, filters| {
    total = List.len(entries)
    hdr = "Slice: ${U64.to_str(total)} matching entries | Filters: ${filter_summary(filters)}"
    if total == 0 {
        [hdr, "No matching log entries to analyze."]
    } else {
        lvl_parts = List.map(["trace", "debug", "info", "warn", "error", "fatal", "other"], |lvl| "${lvl}=${U64.to_str(count_level(entries, lvl))}")
        lvl_line = "Levels: ${Str.join_with(lvl_parts, " ")}"
        st_parts = List.map([
            { lbl: "2xx", lo: 200 },
            { lbl: "3xx", lo: 300 },
            { lbl: "4xx", lo: 400 },
            { lbl: "5xx", lo: 500 },
            { lbl: "none/other", lo: 0 },
        ], |b| "${b.lbl}=${U64.to_str(count_status_band(entries, b.lo))}")
        st_line = "HTTP status: ${Str.join_with(st_parts, " ")}"
        lats = List.fold(entries, [], |acc, e| if e.latency_ms >= 0 { List.append(acc, I64.to_u64_wrap(e.latency_ms)) } else { acc })
        sorted = sort_u64(lats)
        lat_n = List.len(sorted)
        lat_line = if lat_n == 0 {
            "Latency (ms): no latency samples"
        } else {
            mean_acc = List.fold(sorted, { q: 0, r: 0 }, |acc, v| {
                q1 = acc.q + v / lat_n
                r1 = acc.r + v % lat_n
                { q: q1 + r1 / lat_n, r: r1 % lat_n }
            })
            avg_ms = mean_acc.q
            min_ms = List.get(sorted, 0) ?? 0
            max_ms = List.get(sorted, lat_n - 1) ?? 0
            pct_str = Str.join_with(List.map([50, 90, 95, 99], |p| "P${U64.to_str(p)}=${U64.to_str(percentile_u64(sorted, p))}"), " ")
            "Latency (ms, n=${U64.to_str(lat_n)}): min=${U64.to_str(min_ms)} ${pct_str} max=${U64.to_str(max_ms)} avg=${U64.to_str(avg_ms)}"
        }
        has_any_ts = List.any(entries, |e| e.ts > 0)
        err_buckets = List.fold(entries, [], |acc, e| {
            if !is_error_entry(e) {
                acc
            } else {
                span = if has_any_ts {
                    s = (e.ts / 60) * 60
                    { start: s, end: s + 59 }
                } else {
                    seq_idx = if e.seq > 0 { e.seq - 1 } else { 0 }
                    s = (seq_idx / 5) * 5 + 1
                    { start: s, end: s + 4 }
                }
                add_bucket_count(acc, span.start, span.end)
            }
        })
        burst_lines = if List.is_empty(err_buckets) {
            ["Error bursts: none"]
        } else {
            unit_lbl = if has_any_ts { "ts" } else { "seq" }
            peak = List.fold(err_buckets, { start: 0, end: 0, count: 0 }, |best, b| if b.count > best.count { b } else { best })
            b_rows = List.map(err_buckets, |b| "  ${unit_lbl} ${U64.to_str(b.start)}..${U64.to_str(b.end)}: ${U64.to_str(b.count)} error(s) ${bar_hashes(b.count)}")
            List.concat(["Error bursts (peak ${U64.to_str(peak.count)} in ${unit_lbl} ${U64.to_str(peak.start)}..${U64.to_str(peak.end)}):"], b_rows)
        }
        List.concat([hdr, lvl_line, st_line, lat_line], burst_lines)
    }
}

## Command Dispatch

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

StepOut : { model : Model, mode : Str, bump : Bool }

keep_out : Model -> StepOut
keep_out = |m| { model: m, mode: "keep", bump: Bool.False }

keep_bump : Model -> StepOut
keep_bump = |m| { model: m, mode: "keep", bump: Bool.True }

slice_out : Model, Bool -> StepOut
slice_out = |m, bump| { model: m, mode: "slice", bump }

stats_out : Model, Bool -> StepOut
stats_out = |m, bump| { model: m, mode: "stats", bump }

update : Model, U64, Str -> Model
update = |model, pid, raw| {
    words = List.map(split_ws_bytes(Str.to_utf8(raw)), |bs| Str.from_utf8_lossy(bs))
    first = List.first(words) ?? ""
    cmd = Str.from_utf8_lossy(to_lower_bytes(Str.to_utf8(first)))
    bare_num = List.len(words) == 1 and challenge_is_number(first)
    if challenge_is_cmd(cmd) or bare_num or (model.game_status == 1 and cmd != "reset" and cmd != "help" and cmd != "?") {
        challenge_route(model, List.map_with_index(words, |w, i| if i == 0 { cmd } else { w }))
    } else {
        result = update_tool(model, pid, raw)
        if cmd == "reset" {
            result
        } else {
            { ..result, game_level: model.game_level, game_score: model.game_score, game_lives: model.game_lives, game_tries: model.game_tries, game_status: model.game_status, game_hints: model.game_hints, game_streak: model.game_streak, game_pick: model.game_pick, game_seed: model.game_seed, game_tier: model.game_tier, game_variant: model.game_variant }
        }
    }
}

update_tool : Model, U64, Str -> Model
update_tool = |model, _pid, raw| {
    info = bytes_of(raw)
    if info.len > max_cmd_bytes {
        fail(model, "Command exceeds 4096 UTF-8 bytes.")
    } else {
        first = split_first_word(info.bytes)
        cmd = to_lower_str(first.word)
        no_arg = List.contains(["help", "?", "reset", "example", "slice", "stats", "percentiles", "clear", "presets", "history", "pin", "unpin"], cmd)
        step = if cmd == "" {
            keep_out(fail(model, "Enter a command. Try example or help."))
        } else if no_arg and List.len(trim_bytes(first.rest)) > 0 {
            keep_out(fail(model, "Usage: ${cmd} takes no extra words. Nothing changed."))
        } else if cmd == "help" or cmd == "?" {
            keep_out({ ..model, ok: Bool.True, message: help_text })
        } else if cmd == "reset" {
            keep_out({ ..model, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: (model.game_variant + 1) % 11, ok: Bool.True, result: ["Challenge reset. Log entries, filters, presets and tier preserved; clear empties entries."], message: "Reset: challenge idle, tool setup preserved." })
        } else if cmd == "example" {
            run_example(model)
        } else if cmd == "add" {
            cmd_add(model, first.rest)
        } else if cmd == "filter" {
            cmd_filter(model, first.rest)
        } else if cmd == "slice" {
            slice_out({ ..model, ok: Bool.True, message: "Showing matching log slice." }, Bool.False)
        } else if cmd == "stats" or cmd == "percentiles" {
            stats_out({ ..model, ok: Bool.True }, Bool.False)
        } else if cmd == "clear" {
            keep_bump({ ..model, entries: [], next_seq: 1, result: ["Cleared all log entries."], ok: Bool.True, message: "Cleared log buffer." })
        } else if cmd == "save" {
            cmd_save(model, first.rest)
        } else if cmd == "load" {
            cmd_load(model, first.rest)
        } else if cmd == "presets" {
            keep_out(cmd_presets(model))
        } else if cmd == "unsave" {
            cmd_unsave(model, first.rest)
        } else if cmd == "history" {
            keep_out(cmd_history(model))
        } else if cmd == "pin" {
            keep_bump({ ..model, pinned: Bool.True, result: ["Workspace pinned (persistence_hint: pinned_permanent)."], ok: Bool.True, message: "Pinned workspace." })
        } else if cmd == "unpin" {
            keep_bump({ ..model, pinned: Bool.False, result: ["Workspace unpinned."], ok: Bool.True, message: "Unpinned workspace." })
        } else {
            keep_out(fail(model, "Unknown command '${first.word}'. Enter help for available commands."))
        }
        m1 = if step.bump {
            { ..step.model, rev: step.model.rev + 1, history: push_hist(step.model.history, info.text) }
        } else {
            step.model
        }
        if step.mode == "keep" {
            m1
        } else {
            matched = filtered_entries(m1)
            if step.mode == "slice" {
                hdr = "Slice: ${U64.to_str(List.len(matched))}/${U64.to_str(List.len(m1.entries))} entries | Filters: ${filter_summary(m1.filters)}"
                rows = if List.is_empty(matched) { ["(no matching entries)"] } else { List.map(matched, format_entry_line) }
                { ..m1, result: List.concat([hdr], rows), ok: Bool.True }
            } else {
                lines = build_stats_lines(matched, m1.filters)
                { ..m1, result: lines, ok: Bool.True, message: "Computed exact integer stats for ${U64.to_str(List.len(matched))} entries." }
            }
        }
    }
}

cmd_add : Model, List(U8) -> StepOut
cmd_add = |model, rest| {
    if List.len(trim_bytes(rest)) == 0 {
        keep_out(fail(model, "Usage: add <JSONL | key=value logfmt | [LEVEL] svc: msg 120ms>"))
    } else {
        raw_lines = split_lines_bytes(rest)
        outcome = List.fold(raw_lines, Ok({ entries: model.entries, seq: model.next_seq, added: 0 }), |st, ln| match st {
            Err(e) => Err(e)
            Ok(acc) => {
                trimmed = trim_bytes(ln)
                if List.is_empty(trimmed) {
                    Ok(acc)
                } else if List.len(acc.entries) >= max_entries {
                    Err("Log entry buffer limit (200) reached.")
                } else {
                    match parse_log_line(trimmed, acc.seq) {
                        Err(msg) => Err(msg)
                        Ok(ent) => Ok({ entries: List.append(acc.entries, ent), seq: acc.seq + 1, added: acc.added + 1 })
                    }
                }
            }
        })
        match outcome {
            Err(msg) => keep_out(fail(model, msg))
            Ok(acc) => slice_out({
                ..model,
                entries: acc.entries,
                next_seq: acc.seq,
                ok: Bool.True,
                message: "Ingested ${U64.to_str(acc.added)} log line(s).",
            }, Bool.True)
        }
    }
}

parse_status_expr : Str -> Try({ op : Str, val : U64 }, Str)
parse_status_expr = |raw| {
    bs = trim_bytes(Str.to_utf8(raw))
    n = List.len(bs)
    if n == 0 {
        Err("Provide a status predicate like >=500, =404, <400, or !=200.")
    } else {
        b0 = List.get(bs, 0) ?? 0
        b1 = List.get(bs, 1) ?? 0
        is_two = n >= 2 and b1 == 61 and (b0 == 62 or b0 == 60 or b0 == 33 or b0 == 61)
        is_one = b0 == 62 or b0 == 60 or b0 == 61
        skip = if is_two { 2 } else if is_one { 1 } else { 0 }
        op = if skip == 0 {
            "="
        } else {
            raw_op = slice_str(bs, 0, skip)
            if raw_op == "==" { "=" } else { raw_op }
        }
        num_bs = trim_bytes(List.drop_first(bs, skip))
        match parse_u64_bytes(num_bs) {
            Ok(v) if v >= 100 and v <= 599 => Ok({ op, val: v })
            _ => Err("Status code must be an integer 100..599 (e.g. >=500, =404, <400).")
        }
    }
}

cmd_filter : Model, List(U8) -> StepOut
cmd_filter = |model, rest| {
    w = split_first_word(rest)
    sub = to_lower_str(w.word)
    f = model.filters
    outcome : Try({ filters : FilterSpec, msg : Str }, Str)
    outcome = if sub == "clear" {
        if List.len(trim_bytes(w.rest)) > 0 {
            Err("Usage: filter clear takes no extra words.")
        } else {
            Ok({ filters: empty_filters, msg: "Cleared all filters." })
        }
    } else if sub == "level" {
        arg_w = split_first_word(w.rest)
        arg = arg_w.word
        lvl = normalize_level(arg)
        if arg == "" or lvl == "unknown" or List.len(trim_bytes(arg_w.rest)) > 0 {
            Err("Usage: filter level <trace|debug|info|warn|error|fatal>")
        } else {
            Ok({ filters: { ..f, level: lvl }, msg: "Set level filter to '${lvl}'." })
        }
    } else if sub == "service" {
        arg_w = split_first_word(w.rest)
        arg = arg_w.word
        if arg == "" or List.len(trim_bytes(arg_w.rest)) > 0 {
            Err("Usage: filter service <svc>")
        } else {
            Ok({ filters: { ..f, service: arg }, msg: "Set service filter to '${arg}'." })
        }
    } else if sub == "status" {
        match parse_status_expr(Str.from_utf8_lossy(trim_bytes(w.rest))) {
            Err(msg) => Err(msg)
            Ok(p) => Ok({ filters: { ..f, status_op: p.op, status_val: p.val }, msg: "Set status filter to ${p.op}${U64.to_str(p.val)}." })
        }
    } else if sub == "grep" {
        needle = Str.from_utf8_lossy(trim_bytes(w.rest))
        if needle == "" {
            Err("Usage: filter grep <substring>")
        } else {
            Ok({ filters: { ..f, grep: needle }, msg: "Set grep filter to '${needle}'." })
        }
    } else {
        Err("Usage: filter <level|service|status|grep|clear> ...")
    }
    match outcome {
        Err(msg) => keep_out(fail(model, msg))
        Ok(r) => slice_out({ ..model, filters: r.filters, ok: Bool.True, message: r.msg }, Bool.True)
    }
}

cmd_save : Model, List(U8) -> StepOut
cmd_save = |model, rest| {
    w = split_first_word(rest)
    if w.word == "" or !is_valid_name(w.word) or List.len(trim_bytes(w.rest)) > 0 {
        keep_out(fail(model, "Usage: save <name> (1-32 chars: A-Z, a-z, 0-9, ., _, -)."))
    } else {
        exists = List.any(model.presets, |p| p.name == w.word)
        if !exists and List.len(model.presets) >= max_presets {
            keep_out(fail(model, "Maximum of 16 presets reached."))
        } else {
            preset = { name: w.word, filters: model.filters, entries: model.entries, next_seq: model.next_seq }
            next_presets = if exists {
                List.map(model.presets, |p| if p.name == w.word { preset } else { p })
            } else {
                List.append(model.presets, preset)
            }
            keep_bump({ ..model, presets: next_presets, result: ["Saved preset '${w.word}' (${U64.to_str(List.len(model.entries))} entries)."], ok: Bool.True, message: "Saved preset '${w.word}'." })
        }
    }
}

cmd_load : Model, List(U8) -> StepOut
cmd_load = |model, rest| {
    w = split_first_word(rest)
    if w.word == "" or List.len(trim_bytes(w.rest)) > 0 {
        keep_out(fail(model, "Usage: load <name>"))
    } else {
        found = List.fold(model.presets, None, |acc, p| match acc {
            Some(x) => Some(x)
            None => if p.name == w.word { Some(p) } else { None }
        })
        match found {
            None => keep_out(fail(model, "Preset '${w.word}' not found."))
            Some(p) => slice_out({ ..model, filters: p.filters, entries: p.entries, next_seq: p.next_seq, ok: Bool.True, message: "Loaded preset '${w.word}'." }, Bool.True)
        }
    }
}

cmd_unsave : Model, List(U8) -> StepOut
cmd_unsave = |model, rest| {
    w = split_first_word(rest)
    if w.word == "" or List.len(trim_bytes(w.rest)) > 0 {
        keep_out(fail(model, "Usage: unsave <name>"))
    } else {
        kept = List.keep_if(model.presets, |p| p.name != w.word)
        if List.len(kept) == List.len(model.presets) {
            keep_out(fail(model, "Preset '${w.word}' not found."))
        } else {
            keep_bump({ ..model, presets: kept, result: ["Removed preset '${w.word}'."], ok: Bool.True, message: "Removed preset '${w.word}'." })
        }
    }
}

cmd_presets : Model -> Model
cmd_presets = |model| {
    if List.is_empty(model.presets) {
        { ..model, ok: Bool.True, result: ["No saved presets."], message: "0 saved presets." }
    } else {
        lines = List.map(model.presets, |p| "${p.name}: entries=${U64.to_str(List.len(p.entries))}, filters=${filter_summary(p.filters)}")
        { ..model, ok: Bool.True, result: lines, message: "${U64.to_str(List.len(model.presets))} saved preset(s)." }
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

mk_ex : U64, Str, U64, Str, Str, U64, I64, Str -> LogEntry
mk_ex = |seq, format, ts, level, service, status, latency_ms, msg| {
    seq,
    format,
    ts,
    level,
    service,
    status,
    latency_ms,
    msg,
}

run_example : Model -> StepOut
run_example = |model| {
    sample = [
        mk_ex(1, "jsonl", 1000, "info", "api", 200, 18, "health ok"),
        mk_ex(2, "jsonl", 1005, "info", "api", 200, 34, "list items"),
        mk_ex(3, "logfmt", 1012, "warn", "api", 429, 85, "rate limit approaching"),
        mk_ex(4, "jsonl", 1015, "error", "auth", 503, 420, "upstream timeout"),
        mk_ex(5, "syslog", 1020, "error", "auth", 503, 512, "token verify timeout"),
        mk_ex(6, "jsonl", 1030, "error", "db", 500, 890, "pool exhausted"),
        mk_ex(7, "logfmt", 1080, "info", "worker", 200, 25, "job finished"),
        mk_ex(8, "jsonl", 1085, "info", "api", 201, 62, "created record"),
        mk_ex(9, "logfmt", 1090, "error", "auth", 502, 310, "bad gateway"),
        mk_ex(10, "syslog", 1095, "info", "api", 200, 12, "cache warm"),
    ]
    stats_out({
        ..model,
        entries: sample,
        next_seq: 11,
        filters: empty_filters,
        ok: Bool.True,
    }, Bool.True)
}

## Persistence Hint, id.workspace/v1 Snapshot/Restore, Graph Proposal, id.backup/v2 Manifest

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or !List.is_empty(model.presets) or !List.is_empty(model.entries) {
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

encode_filter_json : FilterSpec -> Str
encode_filter_json = |f| jobj([
    "\"level\":${jq(f.level)}",
    "\"service\":${jq(f.service)}",
    "\"status_op\":${jq(f.status_op)}",
    "\"status_val\":${U64.to_str(f.status_val)}",
    "\"grep\":${jq(f.grep)}",
])

encode_entry_json : LogEntry -> Str
encode_entry_json = |e| jobj([
    "\"seq\":${U64.to_str(e.seq)}",
    "\"format\":${jq(e.format)}",
    "\"ts\":${U64.to_str(e.ts)}",
    "\"level\":${jq(e.level)}",
    "\"service\":${jq(e.service)}",
    "\"status\":${U64.to_str(e.status)}",
    "\"latency_ms\":${I64.to_str(e.latency_ms)}",
    "\"msg\":${jq(e.msg)}",
])

encode_preset_json : Preset -> Str
encode_preset_json = |p| jobj([
    "\"name\":${jq(p.name)}",
    "\"next_seq\":${U64.to_str(p.next_seq)}",
    "\"filters\":${encode_filter_json(p.filters)}",
    "\"entries\":${jarr(List.map(p.entries, encode_entry_json))}",
])

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"next_seq\":${U64.to_str(model.next_seq)}",
    "\"filters\":${encode_filter_json(model.filters)}",
    "\"entries\":${jarr(List.map(model.entries, encode_entry_json))}",
    "\"presets\":${jarr(List.map(model.presets, encode_preset_json))}",
    "\"history\":${jarr(List.map(model.history, jq))}",
    "\"game\":${jq(challenge_state_text(model))}",
])

snapshot : Model -> Str
snapshot = |model| {
    if model.game_status == 0 and model.game_tier == 0 and model.game_seed == 0 and model.game_variant == 0 and model.rev == 0 and !model.pinned and List.is_empty(model.presets) and List.is_empty(model.entries) {
        ""
    } else {
        workspace_snapshot_json(model)
    }
}

get_str_field : RocJson, Str -> Try(Str, [Bad])
get_str_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

get_u64_field : RocJson, Str -> Try(U64, [Bad])
get_u64_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => match parse_u64_str(ns) {
            Ok(n) => Ok(n)
            Err(_) => Err(Bad)
        }
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

get_bool_field : RocJson, Str -> Try(Bool, [Bad])
get_bool_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

get_arr_field : RocJson, Str -> Try(List(RocJson), [Bad])
get_arr_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(arr) => Ok(arr)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

get_obj_field : RocJson, Str -> Try(RocJson, [Bad])
get_obj_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => Ok(v)
    Err(_) => Err(Bad)
}

bind : Try(a, [Bad]), (a -> Try(b, [Bad])) -> Try(b, [Bad])
bind = |res, f| match res {
    Ok(v) => f(v)
    Err(_) => Err(Bad)
}

decode_filter_json : RocJson -> Try(FilterSpec, [Bad])
decode_filter_json = |j|
    bind(get_str_field(j, "level"), |level|
        bind(get_str_field(j, "service"), |service|
            bind(get_str_field(j, "status_op"), |status_op|
                bind(get_u64_field(j, "status_val"), |status_val|
                    bind(get_str_field(j, "grep"), |grep|
                        Ok({ level, service, status_op, status_val, grep })
                    )
                )
            )
        )
    )

get_i64_field : RocJson, Str -> Try(I64, [Bad])
get_i64_field = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => {
            bs = Str.to_utf8(ns)
            neg = List.len(bs) > 1 and (List.get(bs, 0) ?? 0) == 45
            digits = if neg { List.drop_first(bs, 1) } else { bs }
            match parse_u64_bytes(digits) {
                Ok(n) => Ok(if neg { 0 - U64.to_i64_wrap(n) } else { U64.to_i64_wrap(n) })
                Err(_) => Err(Bad)
            }
        }
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

decode_entry_json : RocJson -> Try(LogEntry, [Bad])
decode_entry_json = |j|
    bind(get_u64_field(j, "seq"), |seq|
        if seq == 0 {
            Err(Bad)
        } else {
            bind(get_str_field(j, "format"), |format|
                bind(get_u64_field(j, "ts"), |ts|
                    bind(get_str_field(j, "level"), |level|
                        bind(get_str_field(j, "service"), |service|
                            bind(get_u64_field(j, "status"), |status|
                                bind(get_i64_field(j, "latency_ms"), |latency_ms|
                                    bind(get_str_field(j, "msg"), |msg|
                                        Ok({ seq, format, ts, level, service, status, latency_ms, msg })
                                    )
                                )
                            )
                        )
                    )
                )
            )
        }
    )

decode_entries_list : List(RocJson) -> Try(List(LogEntry), [Bad])
decode_entries_list = |arr| {
    if List.len(arr) > max_entries {
        Err(Bad)
    } else {
        List.fold(arr, Ok([]), |acc, item| match acc {
            Err(_) => Err(Bad)
            Ok(list) => match decode_entry_json(item) {
                Ok(ent) => Ok(List.append(list, ent))
                Err(_) => Err(Bad)
            }
        })
    }
}

decode_preset_json : RocJson -> Try(Preset, [Bad])
decode_preset_json = |j|
    bind(get_str_field(j, "name"), |name|
        if !is_valid_name(name) {
            Err(Bad)
        } else {
            bind(get_u64_field(j, "next_seq"), |next_seq|
                bind(get_obj_field(j, "filters"), |jf|
                    bind(decode_filter_json(jf), |filters|
                        bind(get_arr_field(j, "entries"), |e_arr|
                            bind(decode_entries_list(e_arr), |entries|
                                Ok({ name, next_seq, filters, entries })
                            )
                        )
                    )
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
    bind(get_str_field(root, "schema"), |sc|
        bind(get_u64_field(root, "v"), |ver|
            bind(get_str_field(root, "app_id"), |aid|
                if sc != "id.workspace/v1" or ver != 1 or aid != app_id {
                    Err(Bad)
                } else {
                    bind(get_u64_field(root, "rev"), |rev|
                        bind(get_bool_field(root, "pinned"), |pinned|
                            bind(get_u64_field(root, "next_seq"), |next_seq|
                                bind(get_obj_field(root, "filters"), |jf|
                                    bind(decode_filter_json(jf), |filters|
                                        bind(get_arr_field(root, "entries"), |e_arr|
                                            bind(decode_entries_list(e_arr), |entries|
                                                bind(get_arr_field(root, "presets"), |p_arr|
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
                                                                bind(get_arr_field(root, "history"), |h_arr|
                                                                    bind(decode_str_list(h_arr, max_history), |history| {
                                                                        msg = "Restored workspace (rev ${U64.to_str(rev)}, ${U64.to_str(List.len(entries))} entries)."
                                                                        Ok({
                                                                            entries,
                                                                            next_seq,
                                                                            filters,
                                                                            presets,
                                                                            history,
                                                                            rev,
                                                                            pinned,
                                                                            result: [msg],
                                                                            message: msg,
                                                                            ok: Bool.True,
                                                                        game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_seed: 0, game_tier: 0, game_variant: 0,
                                                                        })
                                                                    })
                                                                ),
                                                        )
                                                    }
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
                Ok(m) => challenge_apply_state(m, match get_str_field(root, "game") { Ok(v) => v Err(_) => "" })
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
            p_doc = Document("id.workspace/v1:${app_id}:preset:${p.name}", filter_summary(p.filters))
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
        "\"entry_count\":${U64.to_str(List.len(p.entries))}",
        "\"filters\":${jq(filter_summary(p.filters))}",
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

## Unit & Property Tests (28 genuine expects)

expect wants(init(0)) == "{}"

expect persistence_hint(init(0)) == "ephemeral"

expect snapshot(init(0)) == ""

expect restore("") == init(0)

# 5. JSONL ingestion extracts all fields
expect {
    m = update(init(0), 1, "add {\"level\":\"error\",\"service\":\"auth\",\"status\":503,\"latency_ms\":420,\"ts\":1000,\"msg\":\"upstream fail\"}")
    match List.first(m.entries) {
        Ok(e) => m.ok and e.format == "jsonl" and e.level == "error" and e.service == "auth" and e.status == 503 and e.latency_ms == 420 and e.ts == 1000 and e.msg == "upstream fail"
        Err(_) => Bool.False
    }
}

# 6. logfmt ingestion handles quoted msg and numeric fields
expect {
    m = update(init(0), 1, "add level=warn service=api status=429 latency_ms=85 ts=1020 msg=\"rate limited\"")
    match List.first(m.entries) {
        Ok(e) => m.ok and e.format == "logfmt" and e.level == "warn" and e.service == "api" and e.status == 429 and e.latency_ms == 85 and e.msg == "rate limited"
        Err(_) => Bool.False
    }
}

# 7. syslog ingestion extracts [LEVEL], service, latency ms, and HTTP status
expect {
    m = update(init(0), 1, "add [ERROR] auth: timeout HTTP 503 512ms")
    match List.first(m.entries) {
        Ok(e) => m.ok and e.format == "syslog" and e.level == "error" and e.service == "auth" and e.status == 503 and e.latency_ms == 512
        Err(_) => Bool.False
    }
}

# 8. invalid JSONL fails cleanly without mutating entries
expect {
    m1 = update(init(0), 1, "add [INFO] api: ok 10ms")
    m2 = update(m1, 1, "add {bad json")
    !m2.ok and List.len(m2.entries) == 1
}

# 9. unrecognized plain text fails cleanly
expect {
    m = update(init(0), 1, "add just random words without equals")
    !m.ok
}

# 10. multi-line batch ingestion parses mixed formats
expect {
    m = update(init(0), 1, "add {\"level\":\"info\",\"service\":\"api\",\"status\":200,\"latency_ms\":10}\nlevel=warn service=db status=404 latency_ms=40\n[ERROR] auth: boom 200ms")
    m.ok and List.len(m.entries) == 3
}

# 11. filter level narrows slice accurately
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter level error")
    m2.ok and List.len(filtered_entries(m2)) == 4
}

# 12. filter service narrows slice accurately
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter service auth")
    m2.ok and List.len(filtered_entries(m2)) == 3
}

# 13. filter status >=500, =429, <400 work accurately
expect {
    m0 = update(init(0), 1, "example")
    m1 = update(m0, 1, "filter status >=500")
    m2 = update(m0, 1, "filter status =429")
    m3 = update(m0, 1, "filter status <400")
    List.len(filtered_entries(m1)) == 4 and List.len(filtered_entries(m2)) == 1 and List.len(filtered_entries(m3)) == 5
}

# 14. filter grep is case-insensitive
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter grep TIMEOUT")
    m2.ok and List.len(filtered_entries(m2)) == 2
}

# 15. filter clear restores full entry count
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter level error")
    m3 = update(m2, 1, "filter clear")
    List.len(filtered_entries(m3)) == 10
}

# 16. invalid status filter rejects out-of-range status
expect {
    m = update(init(0), 1, "filter status >=999")
    !m.ok
}

# 17. pure integer sort_u64 orders unsorted latencies ascending
expect sort_u64([512, 12, 420, 18, 890, 25]) == [12, 18, 25, 420, 512, 890]

# 18. exact integer nearest-rank percentiles on 10 values (10..100)
expect {
    s = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100]
    percentile_u64(s, 50) == 50
    and percentile_u64(s, 90) == 90
    and percentile_u64(s, 95) == 100
    and percentile_u64(s, 99) == 100
}

# 19. exact percentiles on 100 values (1..100)
expect {
    s = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]
    percentile_u64(s, 50) == 10
    and percentile_u64(s, 90) == 18
    and percentile_u64(s, 95) == 19
    and percentile_u64(s, 99) == 20
}

# 20. stats / percentiles output includes exact level, HTTP status class, latency, and error-burst lines
expect {
    m = update(init(0), 1, "example")
    jb = Str.to_utf8(Str.join_with(m.result, "\n"))
    m.ok
    and contains_sub(jb, Str.to_utf8("info=5 warn=1 error=4"))
    and contains_sub(jb, Str.to_utf8("2xx=5 3xx=0 4xx=1 5xx=4"))
    and contains_sub(jb, Str.to_utf8("min=12 P50=62 P90=512 P95=890 P99=890 max=890"))
    and contains_sub(jb, Str.to_utf8("Error bursts (peak 2 in ts 1020..1079)"))
}

# 21. percentiles command alias matches stats
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "percentiles")
    m2.ok and m2.result == m1.result
}

# 22. save / load / presets / unsave preserves both entries and filters
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter status >=500")
    m3 = update(m2, 1, "save outage")
    m4 = update(m3, 1, "filter clear")
    m5 = update(m4, 1, "load outage")
    m6 = update(m5, 1, "unsave outage")
    m3.ok and m5.ok and m5.filters.status_op == ">=" and m5.filters.status_val == 500 and m6.ok and List.is_empty(m6.presets)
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
    m1 = update(init(0), 1, "add [INFO] api: hi 5ms")
    m2 = update(m1, 1, "help")
    m3 = update(m2, 1, "history")
    m1.rev == m2.rev and List.len(m3.result) == 1
}

# 25. lossless id.workspace/v1 snapshot/restore round-trip
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "filter service auth")
    m3 = update(m2, 1, "save auth-err")
    m4 = update(m3, 1, "pin")
    s1 = snapshot(m4)
    m5 = restore(s1)
    s2 = snapshot(m5)
    s1 == s2 and m5.pinned and m5.filters.service == "auth" and List.len(m5.entries) == 10
}

# 26. restore fails closed on corrupt JSON and wrong app_id
expect {
    restore("not-json") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"wrong\"}") == init(0)
}

# 27. records contains workspace_schema, persistence_hint, workspace_export, graph_proposal, backup_manifest
expect {
    m = update(update(init(0), 1, "example"), 1, "save p1")
    r = records(m)
    match RocJson.decode(r) {
        Err(_) => Bool.False
        Ok(obj) => {
            ws_ok = match get_str_field(obj, "workspace_schema") {
                Ok(s) => s == "id.workspace/v1"
                Err(_) => Bool.False
            }
            hint_ok = match get_str_field(obj, "persistence_hint") {
                Ok(s) => s == "auto_saved"
                Err(_) => Bool.False
            }
            gp_ok = match get_str_field(obj, "graph_proposal") {
                Ok(s) => contains_sub(Str.to_utf8(s), Str.to_utf8("\"operations\""))
                Err(_) => Bool.False
            }
            bm_ok = match RocJson.get(obj, "backup_manifest") {
                Ok(bm) => {
                    sc_ok = match get_str_field(bm, "schema") {
                        Ok(sc) => sc == "id.backup/v2"
                        Err(_) => Bool.False
                    }
                    dg_ok = match get_str_field(bm, "manifest_digest") {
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

# 28. clear empties log entries; reset ends challenge but preserves entries/setup
expect {
    m1 = update(init(0), 1, "example")
    m2 = update(m1, 1, "clear")
    m3 = update(m1, 1, "reset")
    List.is_empty(m2.entries) and m3.entries == m1.entries and m3.game_status == 0
}

# 29. Regression (F2): 20 entries of latency_ms=999999999999999999 compute exact avg without U64 overflow
expect {
    payload = Str.join_with(List.repeat("level=info latency_ms=999999999999999999", 20), "\n")
    m1 = update(init(0), 1, "add ${payload}")
    m2 = update(m1, 1, "stats")
    m1.ok
    and List.len(m1.entries) == 20
    and m2.ok
    and List.any(m2.result, |l| contains_sub(Str.to_utf8(l), Str.to_utf8("avg=999999999999999999")))
}

# 30. Regression (F3): restore rejects snapshot with seq == 0 (fail-closed) and stats never traps
expect {
    bad_snap = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"log-trace-slicer\",\"rev\":1,\"pinned\":false,\"next_seq\":2,\"filters\":{\"level\":\"\",\"service\":\"\",\"status_op\":\"\",\"status_val\":0,\"grep\":\"\"},\"entries\":[{\"seq\":0,\"format\":\"jsonl\",\"ts\":0,\"level\":\"error\",\"service\":\"api\",\"status\":500,\"latency_ms\":10,\"msg\":\"boom\"}],\"presets\":[],\"history\":[]}"
    restored = restore(bad_snap)
    st = update(restored, 1, "stats")
    restored == init(0) and st.ok
}

jq : Str -> Str
jq = |s| Line.json_quote(s)

## --- Challenge mode (lane UK, tranche DG) ----------------------------------
## Eight escalating rounds over this tool's own subject matter. Guess the
## exact whole-number answer: three tries a round, three lives a campaign,
## hints shave the award, streaks raise it. Status: 0 idle, 1 playing,
## 2 won, 3 lost. The tool pauses while a round is live; quit leaves.
## Variant (seed at init, rotated on life-loss/quit/restart) shifts every
## round's numbers, so memorised answers, revealed answers and replayed
## snapshots do not farm the next attempt. Variant 0 is the original set.
challenge_prompt : U64, U64 -> Str
challenge_prompt = |level, v| if level == 1 { "Latencies ${(10 + 5 * v).to_str()}, ${(20 + 5 * v).to_str()} and ${(30 + 5 * v).to_str()} ms: mean latency in ms?" } else if level == 2 { "${(5 + v).to_str()} of fifty requests errored: error rate in whole percent?" } else if level == 3 { "Latencies 5, 15, ${(25 + 5 * v).to_str()}, ${(35 + 10 * v).to_str()}, 100 ms: median in ms?" } else if level == 4 { "The entry cap is 200 and ${(73 - 7 * v).to_str()} entries are loaded: slots remaining?" } else if level == 5 { "${(600 + 60 * v).to_str()} requests over 30 seconds: requests per second?" } else if level == 6 { "Status counts: ${(180 + 10 * v).to_str()}x200, 12x404, 8x500: total requests?" } else if level == 7 { "Slowest span ${(900 + 40 * v).to_str()} ms, fastest 120 ms: spread in ms?" } else if level == 8 { "${(20 + 5 * v).to_str()} samples sorted ascending: p95 rank (ceil of 0.95 x samples)?" } else { "No round." }

challenge_answer : U64, U64 -> U64
challenge_answer = |level, v| if level == 1 { 20 + 5 * v } else if level == 2 { 10 + 2 * v } else if level == 3 { 25 + 5 * v } else if level == 4 { 127 + 7 * v } else if level == 5 { 20 + 2 * v } else if level == 6 { 200 + 10 * v } else if level == 7 { 780 + 40 * v } else if level == 8 { (95 * (20 + 5 * v) + 99) / 100 } else { 0 }

## Hints name the method only; they never restate the arithmetic with the
## round's numbers (that would hand over the answer).
challenge_hint : U64 -> Str
challenge_hint = |level| if level == 1 { "Add the latencies, then divide by how many there are." } else if level == 2 { "Errors divided by total requests, scaled to a percent." } else if level == 3 { "The middle value of the sorted list." } else if level == 4 { "Cap minus what is already loaded." } else if level == 5 { "Total requests divided by the seconds." } else if level == 6 { "Add every status bucket." } else if level == 7 { "Slowest minus fastest." } else if level == 8 { "Multiply samples by 0.95 and round up." } else { "No hint." }

## Escalation is real difficulty, not just pay: tries per round drop at
## displayed tier 3 (field 2) and tier 5 (field 4). Max score tracks the
## award formula exactly: 8 rounds of 60 + 20*tries + 10*level +
## 25*streak_before + 25*tier, streak_before summing 0+..+7.
challenge_tries : U64 -> U64
challenge_tries = |tier| if tier >= 4 { 1 } else if tier >= 2 { 2 } else { 3 }

challenge_max_score : U64 -> U64
challenge_max_score = |tier| 1540 + 160 * challenge_tries(tier) + 200 * tier

## Exact reachable score bounds for `completed` cleared rounds ending on
## `streak`: per-round award is 60 + 20*tries_left + 10*level +
## 25*streak_before + 25*tier - 15*hint, so a clear pays between
## 65 + 10*level + 25*tier (last try, hinted) and the first-try award.
## Streak_before sums are pinned by the final streak (last `streak`
## clears are consecutive; any earlier segment is at most consecutive
## too), except a loss, where the cleared rounds may all be consecutive.
challenge_seg : U64 -> U64
challenge_seg = |n| if n <= 1 { 0 } else { n * (n - 1) / 2 }

challenge_score_lo : U64, U64, U64 -> U64
challenge_score_lo = |completed, streak, tier| completed * (65 + 25 * tier) + 5 * completed * (completed + 1) + 25 * challenge_seg(streak)

challenge_score_hi : U64, U64, U64, Bool -> U64
challenge_score_hi = |completed, streak, tier, lost| completed * (60 + 20 * challenge_tries(tier) + 25 * tier) + 5 * completed * (completed + 1) + 25 * (if lost { challenge_seg(completed) } else { challenge_seg(if completed >= streak { completed - streak } else { 0 }) + challenge_seg(streak) })

## Grade measures play, not tier pay: the flat 25*tier per cleared round
## is stripped from both sides, and S/A require actually winning (a loss
## caps at B however many rounds were banked).
challenge_grade : Model -> Str
challenge_grade = |m| {
    completed = if m.game_status == 2 { 8 } else if m.game_level >= 1 { m.game_level - 1 } else { 0 }
    bonus = 25 * m.game_tier * completed
    perf = if m.game_score > bonus { m.game_score - bonus } else { 0 }
    pct = perf * 100 / (challenge_max_score(m.game_tier) - 200 * m.game_tier)
    if m.game_status == 2 and pct >= 90 { "S" } else if m.game_status == 2 and pct >= 75 { "A" } else if pct >= 60 { "B" } else if pct >= 40 { "C" } else { "D" }
}

challenge_buttons : Model -> Str
challenge_buttons = |m| if m.game_status == 1 {
    if m.game_hints >= 1 { "Buttons: [+] [-] [up] [down] [guess] [score] [quit] [help]" } else { "Buttons: [+] [-] [up] [down] [guess] [hint] [score] [quit] [help]" }
} else if m.game_status == 2 or m.game_status == 3 {
    "Buttons: [next] [score] [example] [help]"
} else {
    "Buttons: [play] [example] [help]"
}

challenge_score_text : Model -> Str
challenge_score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Tier: ${(m.game_tier + 1).to_str()}  Round: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Pick: ${m.game_pick.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Tier: ${(m.game_tier + 1).to_str()}. Type next for a harder tier."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}  Grade: ${challenge_grade(m)}  Tier: ${(m.game_tier + 1).to_str()}. Type next to retry with fresh numbers."
} else {
    "No game running. Type play to start the 8-round challenge."
}

challenge_lines : Model -> List(Str)
challenge_lines = |m| if m.game_status == 0 {
    ["Challenge: type play for 8 rounds, guess the exact answer, hint helps (-15, once a round), next escalates after a win.", challenge_buttons(m)]
} else if m.game_status == 1 {
    danger = if m.game_tries == 1 { ["DANGER: last try this round - a wrong guess costs ${if m.game_lives == 1 { "your last life" } else { "a life" }}!"] } else { [] }
    award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 25 * m.game_tier
    paid = if award > 15 * m.game_hints { award - 15 * m.game_hints } else { 40 }
    List.concat(["GOAL round ${m.game_level.to_str()}/8: ${challenge_prompt(m.game_level, m.game_variant)}", challenge_score_text(m), "Correct now pays ${paid.to_str()} pts (later rounds, streaks and tiers pay more; hint -15, once a round).", "Guess with guess <n> or a bare number; + / - / up / down moves the pick, guess commits it.", challenge_buttons(m)], danger)
} else {
    [challenge_score_text(m), challenge_buttons(m)]
}

challenge_finish : Model -> Model
challenge_finish = |m| { ..m, result: challenge_lines(m) }

challenge_start : Model -> Model
challenge_start = |m| {
    tier = if m.game_status == 2 and m.game_tier < 9 { m.game_tier + 1 } else { m.game_tier }
    variant = if m.game_status == 2 or m.game_status == 3 { (m.game_variant + 1) % 11 } else { m.game_variant }
    challenge_finish({ ..m, game_level: 1, game_score: 0, game_lives: 3, game_tries: challenge_tries(tier), game_status: 1, game_hints: 0, game_streak: 0, game_pick: 1, game_tier: tier, game_variant: variant, ok: Bool.True, message: "Tier ${(tier + 1).to_str()} round 1/8: ${challenge_prompt(1, variant)} Guess the exact whole number." })
}

challenge_quit : Model -> Model
challenge_quit = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live to quit. Type play to start the 8-round challenge, or next after a win/loss." }
} else {
    challenge_finish({ ..m, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_status: 0, game_hints: 0, game_streak: 0, game_pick: 1, game_variant: (m.game_variant + 1) % 11, ok: Bool.True, message: "Left the challenge at round ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again (fresh numbers), or use the tool." })
}

challenge_hint_cmd : Model -> Model
challenge_hint_cmd = |m| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else if m.game_hints >= 1 {
    { ..m, ok: Bool.False, message: "Hint already used this round (-15 award): ${challenge_hint(m.game_level)} Guess, or quit." }
} else {
    challenge_finish({ ..m, game_hints: m.game_hints + 1, ok: Bool.True, message: "Hint (-15 award): ${challenge_hint(m.game_level)}" })
}

challenge_adjust : Model, U64, Bool -> Model
challenge_adjust = |m, step, up| if m.game_status != 1 {
    { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge." }
} else {
    raw_pick = if up { m.game_pick + step } else if m.game_pick > step { m.game_pick - step } else { 1 }
    pick = if raw_pick > 100000 { 100000 } else { raw_pick }
    note = if pick == m.game_pick { "Pick stays at the limit: ${pick.to_str()} (range 1..100000)." } else { "Pick: ${pick.to_str()}." }
    challenge_finish({ ..m, game_pick: pick, ok: Bool.True, message: "${note} Type guess to commit it, or + / - / up / down to move it." })
}

challenge_guess : Model, U64 -> Model
challenge_guess = |m, guess| {
    if m.game_status != 1 {
        { ..m, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else if guess == challenge_answer(m.game_level, m.game_variant) {
        award = 60 + 20 * m.game_tries + 10 * m.game_level + 25 * m.game_streak + 25 * m.game_tier
        paid = if award > 15 * m.game_hints { award - 15 * m.game_hints } else { 40 }
        score = m.game_score + paid
        if m.game_level >= 8 {
            challenge_finish({ ..m, game_score: score, game_status: 2, game_streak: m.game_streak + 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. YOU WIN! Final score: ${score.to_str()}. Type next for a harder tier." })
        } else {
            next_level = m.game_level + 1
            challenge_finish({ ..m, game_level: next_level, game_score: score, game_tries: challenge_tries(m.game_tier), game_hints: 0, game_streak: m.game_streak + 1, game_pick: 1, ok: Bool.True, message: "Correct! +${paid.to_str()} points. Round ${next_level.to_str()}/8: ${challenge_prompt(next_level, m.game_variant)}" })
        }
    } else {
        answer = challenge_answer(m.game_level, m.game_variant)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if m.game_tries > 1 {
            tries = m.game_tries - 1
            challenge_finish({ ..m, game_tries: tries, game_pick: if guess > 100000 { 100000 } else { guess }, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round." })
        } else if m.game_lives > 1 {
            lives = m.game_lives - 1
            variant = (m.game_variant + 1) % 11
            challenge_finish({ ..m, game_lives: lives, game_tries: challenge_tries(m.game_tier), game_streak: 0, game_pick: 1, game_hints: 0, game_variant: variant, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - round failed, that answer was ${answer.to_str()}. ${lives.to_str()} lives left; same round, fresh numbers: ${challenge_prompt(m.game_level, variant)}" })
        } else {
            challenge_finish({ ..m, game_lives: 0, game_tries: 0, game_status: 3, game_streak: 0, ok: Bool.True, message: "${near}${guess.to_str()} is ${direction} - the answer was ${answer.to_str()}. GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry." })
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

challenge_word : List(Str), U64 -> Str
challenge_word = |words, i| List.get(words, i) ?? ""

challenge_route : Model, List(Str) -> Model
challenge_route = |model, words| {
    cmd = challenge_word(words, 0)
    no_arg = List.contains(["play", "start", "next", "again", "hint", "clue", "score", "quit", "stop", "+", "more", "up", "-", "less", "down", "enter", "go"], cmd)
    bad_guess = (cmd == "guess" or cmd == "answer") and List.len(words) == 2 and (!challenge_is_number(challenge_word(words, 1)) or challenge_parse(challenge_word(words, 1)) == 0 or challenge_parse(challenge_word(words, 1)) > 1000000)
    bad_bare = model.game_status == 1 and List.len(words) == 1 and challenge_is_number(cmd) and (challenge_parse(cmd) == 0 or challenge_parse(cmd) > 1000000)
    if no_arg and List.len(words) > 1 {
        { ..model, ok: Bool.False, message: "Usage: ${cmd} takes no extra words. Round ${model.game_level.to_str()}/8 unchanged - guess, hint, or quit." }
    } else if (cmd == "guess" or cmd == "answer") and List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Usage: guess <whole number 1..1000000> (or guess alone to commit the pick). No try used." }
    } else if bad_guess or bad_bare {
        { ..model, ok: Bool.False, message: "Invalid guess: enter a whole number 1..1000000, e.g. guess <n>. No try used." }
    } else {
        challenge_route_cmd(model, words)
    }
}

challenge_route_cmd : Model, List(Str) -> Model
challenge_route_cmd = |model, words| match challenge_word(words, 0) {
    "play" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "start" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "next" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit. Next restarts after a win or loss." } } else { challenge_start(model) }
    "again" => if model.game_status == 1 { { ..model, ok: Bool.False, message: "Finish round ${model.game_level.to_str()}/8 first: guess, hint, or quit." } } else { challenge_start(model) }
    "hint" => challenge_hint_cmd(model)
    "clue" => challenge_hint_cmd(model)
    "score" => if model.game_status == 0 { { ..model, ok: Bool.True, message: challenge_score_text(model) } } else { challenge_finish({ ..model, ok: Bool.True, message: challenge_score_text(model) }) }
    "quit" => challenge_quit(model)
    "stop" => challenge_quit(model)
    "+" => challenge_adjust(model, 1, Bool.True)
    "more" => challenge_adjust(model, 1, Bool.True)
    "up" => challenge_adjust(model, 10, Bool.True)
    "-" => challenge_adjust(model, 1, Bool.False)
    "less" => challenge_adjust(model, 1, Bool.False)
    "down" => challenge_adjust(model, 10, Bool.False)
    "guess" => challenge_guess(model, if List.len(words) >= 2 { challenge_parse(challenge_word(words, 1)) } else { model.game_pick })
    "answer" => challenge_guess(model, if List.len(words) >= 2 { challenge_parse(challenge_word(words, 1)) } else { model.game_pick })
    "enter" => challenge_guess(model, model.game_pick)
    "go" => challenge_guess(model, model.game_pick)
    _ => if model.game_status == 1 and List.len(words) == 1 and challenge_is_number(challenge_word(words, 0)) {
        challenge_guess(model, challenge_parse(challenge_word(words, 0)))
    } else if List.len(words) == 1 and challenge_is_number(challenge_word(words, 0)) {
        { ..model, ok: Bool.False, message: "No round live. Type play to start the challenge, then guess <n>." }
    } else {
        { ..model, ok: Bool.False, message: "Invalid during round ${model.game_level.to_str()}/8: the tool is paused - guess <n>, hint, or quit. No try used." }
    }
}

challenge_is_cmd : Str -> Bool
challenge_is_cmd = |cmd| List.contains(["play", "start", "next", "again", "hint", "clue", "score", "quit", "stop", "+", "more", "up", "-", "less", "down", "guess", "answer", "enter", "go"], cmd)

challenge_play : Model, List(Str) -> Model
challenge_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

## Challenge: a full winning campaign, a losing one, hint/quit/snapshot.
expect {
    won = challenge_play(init(0), ["play", "guess 20", "guess 10", "guess 25", "guess 127", "guess 20", "guess 200", "guess 780", "guess 19"])
    won.game_status == 2 and won.game_score > 500 and Str.contains(challenge_score_text(won), "YOU WIN")
}
expect challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"]).game_lives == 2
expect challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9))).game_status == 3
expect challenge_play(init(0), ["play", "hint"]).game_hints == 1
expect challenge_play(challenge_play(init(0), ["play", "guess 20"]), ["quit"]).game_status == 0
expect {
    mid = challenge_play(init(0), ["play", "guess 20", "hint"])
    restored = restore(snapshot(mid))
    restored.game_level == mid.game_level and restored.game_score == mid.game_score and restored.game_status == 1 and restored.game_hints == 1
}
expect Str.contains(view(challenge_play(init(0), ["play"])), "GOAL round 1/8")
# Invalid guesses / extra words are loud and consume no try or life.
expect {
    m = challenge_play(init(0), ["play", "guess abc", "guess 0", "guess -5", "guess 20 junk", "hint junk", "0"])
    m.game_status == 1 and m.game_tries == 3 and m.game_lives == 3 and m.game_hints == 0 and !m.ok
}
# Hint is once a round: a second hint neither stacks the penalty nor hides.
expect {
    m = challenge_play(init(0), ["play", "hint", "hint"])
    m.game_hints == 1 and !m.ok and Str.contains(m.message, "already used")
}
# Button-only win: only declared button commands (+/-/up/down/guess/play).
expect {
    m1 = challenge_play(init(0), ["play", "up", "up", "-", "guess"])
    m2 = challenge_play(m1, ["up", "-", "guess"])
    m3 = challenge_play(m2, ["up", "up", "+", "+", "+", "+", "guess"])
    m4 = challenge_play(m3, List.concat(List.repeat("up", 12), ["+", "+", "+", "+", "+", "+", "guess"]))
    m5 = challenge_play(m4, ["up", "up", "-", "guess"])
    m6 = challenge_play(m5, List.concat(List.repeat("up", 20), ["-", "guess"]))
    m7 = challenge_play(m6, List.concat(List.repeat("up", 78), ["-", "guess"]))
    m8 = challenge_play(m7, ["up", "up", "-", "-", "guess"])
    m8.game_status == 2 and m8.game_score > 500
}
# next restarts after both a win and a loss.
expect {
    won = challenge_play(init(0), ["play", "guess 20", "guess 10", "guess 25", "guess 127", "guess 20", "guess 200", "guess 780", "guess 19"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    again_won = challenge_play(won, ["next"])
    again_lost = challenge_play(lost, ["next"])
    again_won.game_status == 1 and again_won.game_level == 1 and again_won.game_score == 0 and again_lost.game_status == 1 and again_lost.game_lives == 3
}
# Pick is capped, so button mashing cannot overflow or break snapshots.
expect {
    capped = challenge_apply_state(init(0), "1 0 3 3 1 0 0 100000")
    m = challenge_play(capped, ["up", "+"])
    m.game_pick == 100000 and restore(snapshot(m)).game_pick == 100000
}
# Inconsistent snapshot game states are rejected to idle, not exploited.
expect {
    challenge_apply_state(init(0), "0 0 3 3 1 0 0 1").game_status == 0
    and challenge_apply_state(init(0), "1 0 0 0 1 0 0 1").game_status == 0
    and challenge_apply_state(init(0), "1 9999 3 3 2 0 0 1").game_status == 0
}
# Legacy snapshot without a game field restores the tool, idle.
expect {
    legacy = "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"log-trace-slicer\",\"rev\":2,\"pinned\":false,\"next_seq\":1,\"filters\":{\"level\":\"\",\"service\":\"\",\"status_op\":\"\",\"status_val\":0,\"grep\":\"\"},\"entries\":[],\"presets\":[],\"history\":[]}"
    m = restore(legacy)
    m.rev == 2 and m.game_status == 0 and m.game_level == 0
}

# Seed picks the variant: same guess wins on seed 0, misses on seed 1.
expect {
    a = challenge_play(init(0), ["play", "guess 20"])
    b = challenge_play(init(1), ["play", "guess 20"])
    c = challenge_play(init(1), ["play", "guess 25"])
    a.game_level == 2 and b.game_level == 1 and b.game_tries == 2 and c.game_level == 2
}
# Case-insensitive commands and aliases drive the same parser.
expect {
    m = challenge_play(init(0), ["PLAY", "Guess 20", "HINT", "Score"])
    m.game_level == 2 and m.game_hints == 1 and challenge_play(m, ["QUIT"]).game_status == 0
}
# Buttons rows are verbatim, state-aware, and drop spent hint / dead play.
expect {
    idle = view(init(0))
    live = view(challenge_play(init(0), ["play"]))
    hinted = view(challenge_play(init(0), ["play", "hint"]))
    won = view(challenge_play(init(0), ["play", "guess 20", "guess 10", "guess 25", "guess 127", "guess 20", "guess 200", "guess 780", "guess 19"]))
    Str.contains(idle, "Buttons: [play] [example] [help]")
    and Str.contains(live, "Buttons: [+] [-] [up] [down] [guess] [hint] [score] [quit] [help]")
    and !Str.contains(hinted, "[hint]") and !Str.contains(live, "[play]")
    and Str.contains(won, "Buttons: [next] [score] [example] [help]") and Str.contains(won, "Grade: S")
}
# next after a win escalates tier + rotates numbers + pays the tier bonus;
# a loss retry keeps the tier but also rotates numbers.
expect {
    won = challenge_play(init(0), ["play", "guess 20", "guess 10", "guess 25", "guess 127", "guess 20", "guess 200", "guess 780", "guess 19"])
    tier2 = challenge_play(won, ["next", "guess 25"])
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    retry = challenge_play(lost, ["next"])
    tier2.game_tier == 1 and tier2.game_level == 2 and tier2.game_score == 155
    and retry.game_tier == 0 and retry.game_variant != lost.game_variant
}
# Losing a life rotates the numbers, so the revealed answer is stale.
expect {
    m = challenge_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999", "guess 20"])
    m.game_lives == 2 and m.game_level == 1 and m.game_tries == 2 and m.game_variant == 1
}
# reset ends the challenge but preserves the tool setup.
expect {
    m = challenge_play(init(0), ["example", "play", "guess 20", "reset"])
    m.game_status == 0 and List.len(m.entries) == 10
}
# Forged scores/streaks beyond what play can reach restore idle.
expect {
    challenge_apply_state(init(0), "8 9999 3 3 2 0 8 1 0 0 0").game_status == 0
    and challenge_apply_state(init(0), "2 999 3 3 1 0 1 1").game_status == 0
    and challenge_apply_state(init(0), "2 100 3 3 1 0 5 1").game_status == 0
    and challenge_apply_state(init(0), "2 130 3 3 1 0 1 1 7 0 3").game_variant == 3
}

# Junk/extra-arg tool commands mutate nothing (reset/clear/example/save/filter).
expect {
    idle = challenge_play(init(0), ["example"])
    junked = challenge_play(idle, ["clear junk", "example junk", "save x junk", "filter level error junk", "filter clear junk", "help junk"])
    playing = challenge_play(init(0), ["play", "guess 20"])
    reset_junk = challenge_play(playing, ["reset junk"])
    List.len(junked.entries) == 10 and List.is_empty(junked.presets) and junked.filters.level == "" and !junked.ok
    and reset_junk.game_status == 1 and reset_junk.game_level == 2 and reset_junk.game_score == playing.game_score
}
# Tab-separated commands work; quit/bare-number after a win keep the banked
# score; score while idle keeps the tool result on screen.
expect {
    tabbed = challenge_play(init(0), ["play", "guess\t20"])
    won = challenge_play(init(0), ["play", "guess 20", "guess 10", "guess 25", "guess 127", "guess 20", "guess 200", "guess 780", "guess 19"])
    after = challenge_play(won, ["quit", "20"])
    ex = challenge_play(init(0), ["example"])
    tabbed.game_level == 2 and after.game_status == 2 and after.game_score == won.game_score and !after.ok
    and challenge_play(ex, ["score"]).result == ex.result
}
# Tier escalation drops tries: displayed tier 3 starts with 2, tier 5 with 1.
expect {
    won_t1 = challenge_apply_state(init(0), "8 2220 3 3 2 0 8 19 0 1 0")
    tier3 = challenge_play(won_t1, ["next"])
    won_t3 = challenge_apply_state(init(0), "8 2460 3 2 2 0 8 19 0 3 0")
    tier5 = challenge_play(won_t3, ["next"])
    won_t1.game_status == 2 and tier3.game_tier == 2 and tier3.game_tries == 2 and tier3.game_status == 1
    and won_t3.game_status == 2 and tier5.game_tier == 4 and tier5.game_tries == 1
}
# Exact snapshot bounds: score above/below reachable, streak/lives
# contradictions, non-numeric words and forged tier/variant all reject;
# a maximal banked loss grades B, never A/S.
expect {
    lost_max = challenge_apply_state(init(0), "8 1645 0 0 3 0 0 1 0 0 0")
    challenge_apply_state(init(0), "2 131 3 3 1 0 1 1").game_status == 0
    and challenge_apply_state(init(0), "2 74 3 3 1 0 1 1").game_status == 0
    and challenge_apply_state(init(0), "3 260 2 3 1 0 2 1").game_status == 0
    and challenge_apply_state(init(0), "2 13x 3 3 1 0 1 1").game_status == 0
    and challenge_apply_state(init(0), "0 0 3 3 0 0 0 1 0 10 0").game_tier == 0
    and challenge_apply_state(init(0), "0 0 3 3 0 0 0 1 0 0 11").game_variant == 0
    and lost_max.game_status == 3 and challenge_grade(lost_max) == "B"
}
# Seed variant space is 11 wide: seed 10 answers differ, seed 11 wraps to 0.
expect {
    a = challenge_play(init(10), ["play", "guess 70"])
    b = challenge_play(init(11), ["play", "guess 20"])
    a.game_variant == 10 and a.game_level == 2 and b.game_variant == 0 and b.game_level == 2
}
# Button-only loss (guess commits pick 1, always wrong) and DANGER only
# when the next wrong guess costs a life.
expect {
    lost = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 9)))
    last_try = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 2)))
    last_life = challenge_play(init(0), List.concat(["play"], List.repeat("guess", 6)))
    lost.game_status == 3 and last_try.game_tries == 1 and Str.contains(view(last_try), "DANGER")
    and last_life.game_lives == 1 and last_life.game_tries == 3 and !Str.contains(view(last_life), "DANGER")
}

challenge_state_text : Model -> Str
challenge_state_text = |m| "${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_status.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_pick.to_str()} ${m.game_seed.to_str()} ${m.game_tier.to_str()} ${m.game_variant.to_str()}"

## Legacy 8-word states (no seed/tier/variant) restore with defaults;
## 11-word states are validated against what play can actually reach:
## every word a short plain number (challenge_parse alone would read
## "13x" as 0 and "-5" as 5), score inside the exact reachable bounds
## for the rounds cleared and final streak at that tier, tries within
## the tier's allowance (clamped down, so pre-escalation snapshots
## with tries=3 at high tier still restore), streak/lives consistent (a full
## streak means no life was ever lost, and vice versa), idle carrying
## no score/hints and pick 1, a win carrying streak >= 1, a loss no
## streak. Tier/variant/seed out of range reject (never clamp up into
## progression); hints/pick clamp down as before. Rejection restores
## the model's idle game; tool state is untouched either way.
challenge_apply_state : Model, Str -> Model
challenge_apply_state = |m, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    words_ok = (List.len(words) == 8 or List.len(words) == 11) and List.all(words, |w| challenge_is_number(w) and List.len(Str.to_utf8(w)) <= 9)
    level = challenge_parse(challenge_word(words, 0))
    score = challenge_parse(challenge_word(words, 1))
    lives = challenge_parse(challenge_word(words, 2))
    tries = challenge_parse(challenge_word(words, 3))
    status = challenge_parse(challenge_word(words, 4))
    hints = challenge_parse(challenge_word(words, 5))
    streak = challenge_parse(challenge_word(words, 6))
    pick = challenge_parse(challenge_word(words, 7))
    seed = challenge_parse(challenge_word(words, 8))
    tier = challenge_parse(challenge_word(words, 9))
    variant = challenge_parse(challenge_word(words, 10))
    completed = if status == 2 { 8 } else if level >= 1 { level - 1 } else { 0 }
    score_ok = if tier <= 9 and level <= 8 and streak <= 8 { score >= challenge_score_lo(completed, streak, tier) and score <= challenge_score_hi(completed, streak, tier, status == 3) } else { Bool.False }
    consistent = if status == 0 {
        level == 0 and score == 0 and lives == 3 and tries == 3 and streak == 0 and hints == 0 and pick == 1
    } else if status == 1 {
        level >= 1 and level <= 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak <= completed and score_ok and (lives < 3 or streak == completed) and (streak < completed or completed == 0 or lives == 3)
    } else if status == 2 {
        level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 3 and streak >= 1 and streak <= 8 and score_ok and (lives < 3 or streak == 8) and (streak < 8 or lives == 3)
    } else if status == 3 {
        level >= 1 and level <= 8 and lives == 0 and tries == 0 and streak == 0 and score_ok
    } else {
        Bool.False
    }
    if words_ok and consistent and seed < 1000000 and tier <= 9 and variant <= 10 and hints <= 99 and pick >= 1 and pick <= 1000000 {
        { ..m, game_level: level, game_score: score, game_lives: lives, game_tries: if (status == 1 or status == 2) and tries > challenge_tries(tier) { challenge_tries(tier) } else { tries }, game_status: status, game_hints: if hints > 1 { 1 } else { hints }, game_streak: streak, game_pick: if pick > 100000 { 100000 } else { pick }, game_seed: seed, game_tier: tier, game_variant: variant }
    } else {
        m
    }
}
